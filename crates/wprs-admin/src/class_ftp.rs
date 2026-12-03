//! Transport-independent command handling from PemFTP (class-ftp.php).

pub const AUTO_ASCII: i64 = -1;
pub const ASCII: i64 = 0;
pub const BINARY: i64 = 1;
pub const OS_UNIX: &str = "u";
pub const OS_WINDOWS: &str = "w";
pub const OS_MAC: &str = "m";

pub const AUTO_ASCII_EXT: &[&str] = &[
    "ASP", "BAT", "C", "CPP", "CSS", "CSV", "JS", "H", "HTM", "HTML", "SHTML", "INI", "LOG",
    "PHP3", "PHTML", "PL", "PERL", "SH", "SQL", "TXT",
];

pub struct Reply {
    pub code: i64,
    pub message: String,
}

/// Scalar value preserved in `parselisting` / `dirlist` entries to match PHP types.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListingVal {
    Bool(bool),
    Int(i64),
    Str(String),
    Null,
}

/// One parsed entry from `ftp_base::parselisting`, preserving key insertion order.
pub type ListingEntry = Vec<(String, ListingVal)>;

/// Result of `ftp_base::parselisting`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseListingResult {
    Null,
    Empty,
    Entry(ListingEntry),
}

/// The control and data operations supplied by PemFTP's transport subclasses.
pub trait Transport {
    fn execute(&mut self, command: &str, action: &str) -> Option<Reply>;
    fn read_reply(&mut self, action: &str) -> Option<Reply>;
    fn prepare_data(&mut self) -> bool;
    fn read_data(&mut self) -> Option<String>;
    fn close_data(&mut self);
    fn close(&mut self);
    fn set_timeout(&mut self, seconds: i64) -> bool;
    fn message(&mut self, text: &str);
    fn timestamp(&self) -> i64;

    fn connect(&mut self, _host: &str, _port: i64) -> bool {
        false
    }

    fn prepare_data_mode(&mut self, _mode: i64) -> bool {
        self.prepare_data()
    }

    fn read_data_to_writer(
        &mut self,
        _mode: i64,
        writer: &mut dyn std::io::Write,
    ) -> Option<usize> {
        let data = self.read_data()?;
        writer.write_all(data.as_bytes()).ok()?;
        Some(data.len())
    }

    fn write_data_from_reader(&mut self, _mode: i64, _reader: &mut dyn std::io::Read) -> bool {
        false
    }

    fn set_umask(&mut self, _umask: i64) {}

    fn resolve_host(&mut self, host: &str) -> (Option<String>, Option<String>) {
        if host.parse::<std::net::Ipv4Addr>().is_ok() {
            let dns = if host == "127.0.0.1" {
                "localhost".to_owned()
            } else {
                host.to_owned()
            };
            (Some(host.to_owned()), Some(dns))
        } else {
            (Some(host.to_owned()), Some(host.to_owned()))
        }
    }

    fn current_year_utc(&self) -> i32 {
        unix_to_year_utc(self.timestamp())
    }
}

pub struct FtpError {
    pub time: i64,
    pub action: String,
    pub message: String,
    pub description: Option<String>,
}

pub enum Listing {
    Immediate,
    Lines(Vec<String>),
}

pub struct FtpBase<T> {
    pub transport: T,
    pub connected: bool,
    pub ready: bool,
    pub verbose: bool,
    pub local_echo: bool,
    pub os_local: String,
    pub os_remote: String,
    pub last_action: Option<i64>,
    pub passive: bool,
    pub transfer_type: i64,
    pub current_type: Option<i64>,
    pub umask: i64,
    pub timeout: i64,
    pub host: String,
    pub fullhost: String,
    pub port: i64,
    pub dataport: i64,
    pub datahost: String,
    pub buff_size: usize,
    pub login_user: String,
    pub login_password: String,
    pub can_restore: bool,
    pub reply: Reply,
    pub features: Vec<(String, Vec<String>)>,
    pub errors: Vec<FtpError>,
    port_available: bool,
}

impl<T: Transport> FtpBase<T> {
    pub fn new(transport: T, port_available: bool) -> Self {
        Self {
            transport,
            connected: false,
            ready: false,
            verbose: false,
            local_echo: false,
            os_local: OS_UNIX.to_owned(),
            os_remote: OS_UNIX.to_owned(),
            last_action: None,
            passive: !port_available,
            transfer_type: AUTO_ASCII,
            current_type: None,
            umask: 0o22,
            timeout: 30,
            host: String::new(),
            fullhost: String::new(),
            port: 0,
            dataport: 0,
            datahost: String::new(),
            buff_size: 4096,
            login_user: "anonymous".to_owned(),
            login_password: "anon@ftp.com".to_owned(),
            can_restore: false,
            reply: Reply {
                code: 0,
                message: String::new(),
            },
            features: Vec::new(),
            errors: Vec::new(),
            port_available,
        }
    }

    /// `ftp_base::__construct( $port_mode = false, $verb = false, $le = false )`.
    pub fn construct(transport: T, port_mode: bool, verbose: bool, local_echo: bool) -> Self {
        let mut ftp = Self::new(transport, port_mode);
        ftp.local_echo = local_echo;
        ftp.verbose = verbose;
        ftp.send_msg(
            if port_mode {
                "Staring FTP client class"
            } else {
                "Staring FTP client class without PORT mode support"
            },
            true,
        );
        ftp.set_umask(0o22);
        ftp.set_type(AUTO_ASCII);
        ftp.set_timeout(30);
        ftp.set_passive(Some(!port_mode));
        ftp
    }

    /// `ftp_base::ftp_base( $port_mode = false )`.
    pub fn ftp_base_legacy(transport: T, port_mode: bool) -> Self {
        Self::construct(transport, port_mode, false, false)
    }

    /// `ftp_base::SetUmask( $umask = 0022 )`.
    pub fn set_umask(&mut self, umask: i64) -> bool {
        self.umask = umask;
        self.transport.set_umask(umask);
        self.send_msg(&format!("UMASK 0{:o}", umask as u64), true)
    }

    /// `ftp_base::SetServer( $host, $port = 21, $reconnect = true )`.
    pub fn set_server(&mut self, host: &str, port: Option<i64>, reconnect: bool) -> bool {
        let Some(port) = port else {
            self.send_msg("Incorrect port syntax", true);
            return false;
        };
        let (ip, dns) = self.transport.resolve_host(host);
        let ip = ip
            .filter(|s| php_truthy(s))
            .unwrap_or_else(|| host.to_owned());
        let dns = dns
            .filter(|s| php_truthy(s))
            .unwrap_or_else(|| host.to_owned());
        let ip_long = ip
            .parse::<std::net::Ipv4Addr>()
            .ok()
            .map(u32::from)
            .filter(|&v| v != 0);
        if ip_long.is_none() {
            self.send_msg(&format!("Wrong host name/address \"{host}\""), true);
            return false;
        }
        self.host = ip;
        self.fullhost = dns;
        self.port = port;
        self.dataport = port - 1;
        self.send_msg(
            &format!("Host \"{}({}):{}\"", self.fullhost, self.host, self.port),
            true,
        );
        if reconnect && self.connected {
            self.send_msg("Reconnecting", true);
            if !self.quit(true) {
                return false;
            }
            if !self.connect(None) {
                return false;
            }
        }
        true
    }

    /// `ftp_base::connect( $server = null )`.
    pub fn connect(&mut self, server: Option<&str>) -> bool {
        if let Some(server) = server.filter(|s| php_truthy(s))
            && !self.set_server(server, Some(21), true)
        {
            return false;
        }
        if self.ready {
            return true;
        }
        self.send_msg(
            &format!("Local OS : {}", os_full_name(&self.os_local)),
            true,
        );
        if !self.transport.connect(&self.host, self.port) {
            self.send_msg(
                &format!(
                    "Error : Cannot connect to remote host \"{} :{}\"",
                    self.fullhost, self.port
                ),
                true,
            );
            return false;
        }
        self.connected = true;
        self.send_msg(
            &format!(
                "Connected to remote host \"{}:{}\". Waiting for greeting.",
                self.fullhost, self.port
            ),
            true,
        );
        loop {
            if !self.read_reply("_readmsg") {
                return false;
            }
            if !self.check_code() {
                return false;
            }
            self.last_action = Some(self.transport.timestamp());
            if self.reply.code >= 200 {
                break;
            }
        }
        self.ready = true;
        if let Some(syst) = self.systype() {
            let first = syst[0].unwrap_or("");
            let lower = first.to_ascii_lowercase();
            if lower.contains("win") || lower.contains("dos") || lower.contains("novell") {
                self.os_remote = OS_WINDOWS.to_owned();
            } else if lower.contains("os") {
                self.os_remote = OS_MAC.to_owned();
            } else if lower.contains("linux") || lower.contains("unix") {
                self.os_remote = OS_UNIX.to_owned();
            } else {
                self.os_remote = OS_MAC.to_owned();
            }
            self.send_msg(
                &format!("Remote OS: {}", os_full_name(&self.os_remote)),
                true,
            );
        } else {
            self.send_msg("Cannot detect remote OS", true);
        }
        if !self.read_features() {
            self.send_msg("Cannot get features list. All supported - disabled", true);
        } else {
            let names: Vec<_> = self
                .features
                .iter()
                .map(|(name, _)| name.as_str())
                .collect();
            self.send_msg(&format!("Supported features: {}", names.join(", ")), true);
        }
        true
    }

    /// `ftp_base::parselisting( $line )`.
    pub fn parselisting(&self, line: &str) -> ParseListingResult {
        let is_windows = self.os_remote == OS_WINDOWS;
        if is_windows {
            let Ok(Some(groups)) = wprs_php::pcre::preg_match(
                br"/([0-9]{2})-([0-9]{2})-([0-9]{2}) +([0-9]{2}):([0-9]{2})(AM|PM) +([0-9]+|<DIR>) +(.+)/",
                line.as_bytes(),
            ) else {
                return ParseListingResult::Null;
            };
            let g = |i: usize| -> String {
                groups
                    .get(i)
                    .and_then(|o| *o)
                    .map(|(s, e)| String::from_utf8_lossy(&line.as_bytes()[s..e]).into_owned())
                    .unwrap_or_default()
            };
            let month_s = g(1);
            let day_s = g(2);
            let mut year: i64 = g(3).parse().unwrap_or(0);
            if year < 70 {
                year += 2000;
            } else {
                year += 1900;
            }
            let hour_s = g(4);
            let min_s = g(5);
            let ampm = g(6);
            let size_s = g(7);
            let name_s = g(8);
            let isdir = size_s == "<DIR>";
            let hour_n: i64 = hour_s.parse().unwrap_or(0)
                + if ampm.eq_ignore_ascii_case("PM") {
                    12
                } else {
                    0
                };
            let min_n: i64 = min_s.parse().unwrap_or(0);
            let month_n: i64 = month_s.parse().unwrap_or(0);
            let day_n: i64 = day_s.parse().unwrap_or(0);
            let time = ymd_hms_to_unix(year, month_n, day_n, hour_n, min_n, 0);
            return ParseListingResult::Entry(vec![
                ("isdir".into(), ListingVal::Bool(isdir)),
                (
                    "type".into(),
                    ListingVal::Str(if isdir { "d" } else { "f" }.into()),
                ),
                ("size".into(), ListingVal::Str(size_s)),
                ("month".into(), ListingVal::Str(month_s)),
                ("day".into(), ListingVal::Str(day_s)),
                ("year".into(), ListingVal::Int(year)),
                ("hour".into(), ListingVal::Str(hour_s)),
                ("minute".into(), ListingVal::Str(min_s)),
                ("time".into(), ListingVal::Int(time)),
                ("am/pm".into(), ListingVal::Str(ampm)),
                ("name".into(), ListingVal::Str(name_s)),
            ]);
        }

        let parts: Vec<String> = preg_split_spaces_no_empty(line, 9);
        if parts.is_empty() {
            return ParseListingResult::Null;
        }
        let lcount = parts.len();
        if lcount < 8 {
            return ParseListingResult::Empty;
        }
        let first_char = parts[0].as_bytes().first().copied().unwrap_or(0);
        let isdir = first_char == b'd';
        let islink = first_char == b'l';
        let typ = if isdir {
            "d"
        } else if islink {
            "l"
        } else {
            "f"
        };
        let mut entry = vec![
            ("isdir".into(), ListingVal::Bool(isdir)),
            ("islink".into(), ListingVal::Bool(islink)),
            ("type".into(), ListingVal::Str(typ.into())),
            ("perms".into(), ListingVal::Str(parts[0].clone())),
            ("number".into(), ListingVal::Str(parts[1].clone())),
            ("owner".into(), ListingVal::Str(parts[2].clone())),
            ("group".into(), ListingVal::Str(parts[3].clone())),
            ("size".into(), ListingVal::Str(parts[4].clone())),
        ];
        if lcount == 8 {
            let (year, month, day) = sscanf_3_int(&parts[5], '-');
            let (hour, minute) = sscanf_2_int(&parts[6], ':');
            let time = ymd_hms_to_unix(
                year.unwrap_or(0),
                month.unwrap_or(0),
                day.unwrap_or(0),
                hour.unwrap_or(0),
                minute.unwrap_or(0),
                0,
            );
            entry.push(("year".into(), opt_int_val(year)));
            entry.push(("month".into(), opt_int_val(month)));
            entry.push(("day".into(), opt_int_val(day)));
            entry.push(("hour".into(), opt_int_val(hour)));
            entry.push(("minute".into(), opt_int_val(minute)));
            entry.push(("time".into(), ListingVal::Int(time)));
            entry.push(("name".into(), ListingVal::Str(parts[7].clone())));
        } else {
            let month_s = parts[5].clone();
            let day_s = parts[6].clone();
            let (year_val, year_i, hour_val, hour_i, min_val, min_i) = if let Ok(Some(l2)) =
                wprs_php::pcre::preg_match(br"/([0-9]{2}):([0-9]{2})/", parts[7].as_bytes())
            {
                let yr = self.transport.current_year_utc();
                let p7 = parts[7].as_bytes();
                let h_s = l2
                    .get(1)
                    .and_then(|o| *o)
                    .map(|(s, e)| String::from_utf8_lossy(&p7[s..e]).into_owned())
                    .unwrap_or_default();
                let m_s = l2
                    .get(2)
                    .and_then(|o| *o)
                    .map(|(s, e)| String::from_utf8_lossy(&p7[s..e]).into_owned())
                    .unwrap_or_default();
                let h_i = h_s.parse::<i64>().unwrap_or(0);
                let m_i = m_s.parse::<i64>().unwrap_or(0);
                (
                    ListingVal::Str(yr.to_string()),
                    yr as i64,
                    ListingVal::Str(h_s),
                    h_i,
                    ListingVal::Str(m_s),
                    m_i,
                )
            } else {
                let y_s = parts[7].clone();
                let y_i = y_s.parse::<i64>().unwrap_or(0);
                (
                    ListingVal::Str(y_s),
                    y_i,
                    ListingVal::Int(0),
                    0,
                    ListingVal::Int(0),
                    0,
                )
            };
            let day_i = day_s.parse::<i64>().unwrap_or(0);
            let time_val = match parse_month_name(&month_s) {
                Some(mon) => ListingVal::Int(ymd_hms_to_unix(year_i, mon, day_i, hour_i, min_i, 0)),
                None => ListingVal::Bool(false),
            };
            entry.push(("month".into(), ListingVal::Str(month_s)));
            entry.push(("day".into(), ListingVal::Str(day_s)));
            entry.push(("year".into(), year_val));
            entry.push(("hour".into(), hour_val));
            entry.push(("minute".into(), min_val));
            entry.push(("time".into(), time_val));
            entry.push(("name".into(), ListingVal::Str(parts[8].clone())));
        }
        ParseListingResult::Entry(entry)
    }

    /// `ftp_base::mdtm( $pathname )`.
    pub fn mdtm(&mut self, path: &str) -> Option<i64> {
        if !self.has_feature("MDTM") {
            self.push_error("mdtm", "not supported by server", None);
            return None;
        }
        if !self.command(&format!("MDTM {path}"), "mdtm") {
            return None;
        }
        let (mdtm, _) = wprs_php::pcre::preg_replace(
            br"/^[0-9]{3} ([0-9]+).*$/s",
            b"$1",
            self.reply.message.as_bytes(),
            None,
        )
        .expect("constant MDTM pattern");
        let s = String::from_utf8_lossy(&mdtm);
        let year = s.get(0..4).and_then(|p| p.parse::<i64>().ok()).unwrap_or(0);
        let mon = s.get(4..6).and_then(|p| p.parse::<i64>().ok()).unwrap_or(0);
        let day = s.get(6..8).and_then(|p| p.parse::<i64>().ok()).unwrap_or(0);
        let hour = s
            .get(8..10)
            .and_then(|p| p.parse::<i64>().ok())
            .unwrap_or(0);
        let min = s
            .get(10..12)
            .and_then(|p| p.parse::<i64>().ok())
            .unwrap_or(0);
        let sec = s
            .get(12..14)
            .and_then(|p| p.parse::<i64>().ok())
            .unwrap_or(0);
        Some(ymd_hms_to_unix(year, mon, day, hour, min, sec))
    }

    fn resolve_transfer_mode(&self, path: &str) -> i64 {
        if self.transfer_type == ASCII {
            return ASCII;
        }
        if self.transfer_type == AUTO_ASCII
            && let Some(ext) = std::path::Path::new(path)
                .extension()
                .and_then(|e| e.to_str())
            && AUTO_ASCII_EXT.contains(&ext.to_ascii_uppercase().as_str())
        {
            return ASCII;
        }
        BINARY
    }

    /// `ftp_base::fget( $fp, $remotefile, $rest = 0 )`.
    pub fn fget(
        &mut self,
        writer: &mut (impl std::io::Write + std::io::Seek),
        remotefile: &str,
        rest: i64,
    ) -> Option<usize> {
        if self.can_restore && rest != 0 {
            let _ = writer.seek(std::io::SeekFrom::Start(rest.max(0) as u64));
        }
        let mode = self.resolve_transfer_mode(remotefile);
        if !self.transport.prepare_data_mode(mode) {
            return None;
        }
        if self.can_restore && rest != 0 {
            self.restore(&rest.to_string());
        }
        if !self.command(&format!("RETR {remotefile}"), "get") {
            self.transport.close_data();
            return None;
        }
        let out = self.transport.read_data_to_writer(mode, writer);
        self.transport.close_data();
        if !self.read_reply("_readmsg") || !self.check_code() {
            return None;
        }
        out
    }

    /// `ftp_base::get( $remotefile, $localfile = null, $rest = 0 )`.
    pub fn get(&mut self, remotefile: &str, localfile: Option<&str>, rest: i64) -> Option<usize> {
        let localfile = localfile.unwrap_or(remotefile);
        if std::path::Path::new(localfile).exists() {
            self.send_msg("Warning : local file will be overwritten", true);
        }
        let Ok(mut fp) = std::fs::File::create(localfile) else {
            self.push_error(
                "get",
                "cannot open local file",
                Some(&format!("Cannot create \"{localfile}\"")),
            );
            return None;
        };
        if self.can_restore && rest != 0 {
            let _ = std::io::Seek::seek(&mut fp, std::io::SeekFrom::Start(rest.max(0) as u64));
        }
        let mode = self.resolve_transfer_mode(remotefile);
        if !self.transport.prepare_data_mode(mode) {
            return None;
        }
        if self.can_restore && rest != 0 {
            self.restore(&rest.to_string());
        }
        if !self.command(&format!("RETR {remotefile}"), "get") {
            self.transport.close_data();
            return None;
        }
        let out = self.transport.read_data_to_writer(mode, &mut fp);
        drop(fp);
        self.transport.close_data();
        if !self.read_reply("_readmsg") || !self.check_code() {
            return None;
        }
        out
    }

    /// `ftp_base::fput( $remotefile, $fp, $rest = 0 )`.
    pub fn fput(
        &mut self,
        remotefile: &str,
        reader: &mut (impl std::io::Read + std::io::Seek),
        rest: i64,
    ) -> bool {
        if self.can_restore && rest != 0 {
            let _ = reader.seek(std::io::SeekFrom::Start(rest.max(0) as u64));
        }
        let mode = self.resolve_transfer_mode(remotefile);
        if !self.transport.prepare_data_mode(mode) {
            return false;
        }
        if self.can_restore && rest != 0 {
            self.restore(&rest.to_string());
        }
        if !self.command(&format!("STOR {remotefile}"), "put") {
            self.transport.close_data();
            return false;
        }
        let ret = self.transport.write_data_from_reader(mode, reader);
        self.transport.close_data();
        if !self.read_reply("_readmsg") || !self.check_code() {
            return false;
        }
        ret
    }

    /// `ftp_base::put( $localfile, $remotefile = null, $rest = 0 )`.
    pub fn put(&mut self, localfile: &str, remotefile: Option<&str>, rest: i64) -> bool {
        let remotefile = remotefile.unwrap_or(localfile);
        if !std::path::Path::new(localfile).exists() {
            self.push_error(
                "put",
                "cannot open local file",
                Some(&format!("No such file or directory \"{localfile}\"")),
            );
            return false;
        }
        let Ok(mut fp) = std::fs::File::open(localfile) else {
            self.push_error(
                "put",
                "cannot open local file",
                Some(&format!("Cannot read file \"{localfile}\"")),
            );
            return false;
        };
        if self.can_restore && rest != 0 {
            let _ = std::io::Seek::seek(&mut fp, std::io::SeekFrom::Start(rest.max(0) as u64));
        }
        let mode = self.resolve_transfer_mode(localfile);
        if !self.transport.prepare_data_mode(mode) {
            return false;
        }
        if self.can_restore && rest != 0 {
            self.restore(&rest.to_string());
        }
        if !self.command(&format!("STOR {remotefile}"), "put") {
            self.transport.close_data();
            return false;
        }
        let ret = self.transport.write_data_from_reader(mode, &mut fp);
        drop(fp);
        self.transport.close_data();
        if !self.read_reply("_readmsg") || !self.check_code() {
            return false;
        }
        ret
    }

    /// `ftp_base::mput( $local = '.', $remote = null, $continious = false )`.
    pub fn mput(&mut self, local: &str, remote: Option<&str>, continuous: bool) -> bool {
        let Ok(canon) = std::fs::canonicalize(local) else {
            self.push_error(
                "mput",
                "cannot open local folder",
                Some("Cannot stat folder \"\""),
            );
            return false;
        };
        let local_str = canon.to_string_lossy().into_owned();
        if !canon.is_dir() {
            return self.put(&local_str, remote, 0);
        }
        let remote = match remote.filter(|r| php_truthy(r)) {
            Some(r) => {
                if !self.file_exists(r) && !self.mkdir(r) {
                    return false;
                }
                r
            }
            None => ".",
        };
        let Ok(entries) = std::fs::read_dir(&canon) else {
            self.push_error(
                "mput",
                "cannot open local folder",
                Some(&format!("Cannot read folder \"{local_str}\"")),
            );
            return false;
        };
        let mut list: Vec<String> = entries
            .filter_map(|e| e.ok())
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|name| name != "." && name != "..")
            .collect();
        list.sort();
        if list.is_empty() {
            return true;
        }
        let mut ret = true;
        for el in list {
            let child_local = format!("{local_str}/{el}");
            let child_remote = format!("{remote}/{el}");
            let ok = if std::path::Path::new(&child_local).is_dir() {
                self.mput(&child_local, Some(&child_remote), false)
            } else {
                self.put(&child_local, Some(&child_remote), 0)
            };
            if !ok {
                ret = false;
                if !continuous {
                    break;
                }
            }
        }
        ret
    }

    /// `ftp_base::mget( $remote, $local = '.', $continious = false )`.
    pub fn mget(&mut self, remote: &str, local: &str, continuous: bool) -> bool {
        let Some(listing) = self.rawlist(remote, "-lA") else {
            self.push_error(
                "mget",
                "cannot read remote folder list",
                Some(&format!("Cannot read remote folder \"{remote}\" contents")),
            );
            return false;
        };
        let lines = match listing {
            Listing::Immediate => return true,
            Listing::Lines(lines) if lines.is_empty() => return true,
            Listing::Lines(lines) => lines,
        };
        if !std::path::Path::new(local).exists() && std::fs::create_dir(local).is_err() {
            self.push_error(
                "mget",
                "cannot create local folder",
                Some(&format!("Cannot create folder \"{local}\"")),
            );
            return false;
        }
        let mut parsed = Vec::new();
        for line in lines {
            if let ParseListingResult::Entry(entry) = self.parselisting(&line) {
                let name = entry_str(&entry, "name");
                if name != "." && name != ".." {
                    parsed.push(entry);
                }
            }
        }
        let mut ret = true;
        for el in parsed {
            let name = entry_str(&el, "name");
            let typ = entry_str(&el, "type");
            let rpath = format!("{remote}/{name}");
            let lpath = format!("{local}/{name}");
            if typ == "d" {
                if !self.mget(&rpath, &lpath, continuous) {
                    self.push_error(
                        "mget",
                        "cannot copy folder",
                        Some(&format!(
                            "Cannot copy remote folder \"{rpath}\" to local \"{lpath}\""
                        )),
                    );
                    ret = false;
                    if !continuous {
                        break;
                    }
                }
            } else if self.get(&rpath, Some(&lpath), 0).is_none() {
                self.push_error(
                    "mget",
                    "cannot copy file",
                    Some(&format!(
                        "Cannot copy remote file \"{rpath}\" to local \"{lpath}\""
                    )),
                );
                ret = false;
                if !continuous {
                    break;
                }
            }
        }
        ret
    }

    /// `ftp_base::mdel( $remote, $continious = false )`.
    pub fn mdel(&mut self, remote: &str, continuous: bool) -> bool {
        let Some(listing) = self.rawlist(remote, "-la") else {
            self.push_error(
                "mdel",
                "cannot read remote folder list",
                Some(&format!("Cannot read remote folder \"{remote}\" contents")),
            );
            return false;
        };
        let lines = match listing {
            Listing::Immediate => Vec::new(),
            Listing::Lines(lines) => lines,
        };
        let mut parsed = Vec::new();
        for line in lines {
            if let ParseListingResult::Entry(entry) = self.parselisting(&line) {
                let name = entry_str(&entry, "name");
                if name != "." && name != ".." {
                    parsed.push(entry);
                }
            }
        }
        let mut ret = true;
        let mut last_name = String::new();
        for el in parsed {
            let name = entry_str(&el, "name").to_owned();
            last_name.clone_from(&name);
            let typ = entry_str(&el, "type");
            let rpath = format!("{remote}/{name}");
            if typ == "d" {
                if !self.mdel(&rpath, continuous) {
                    ret = false;
                    if !continuous {
                        break;
                    }
                }
            } else if !self.delete(&rpath) {
                self.push_error(
                    "mdel",
                    "cannot delete file",
                    Some(&format!("Cannot delete remote file \"{rpath}\"")),
                );
                ret = false;
                if !continuous {
                    break;
                }
            }
        }
        if !self.rmdir(remote) {
            self.push_error(
                "mdel",
                "cannot delete folder",
                Some(&format!(
                    "Cannot delete remote folder \"{remote}/{last_name}\""
                )),
            );
            ret = false;
        }
        ret
    }

    /// `ftp_base::mmkdir( $dir, $mode = 0777 )`.
    pub fn mmkdir(&mut self, dir: &str, mode: i64) -> bool {
        if !php_truthy(dir) {
            return false;
        }
        if self.is_exists(dir) || dir == "/" {
            return true;
        }
        let parent = php_dirname(dir);
        if !self.mmkdir(&parent, mode) {
            return false;
        }
        let r = self.mkdir(dir);
        self.chmod(dir, mode);
        r
    }

    /// `ftp_base::dirlist( $remote )`.
    pub fn dirlist(&mut self, remote: &str) -> Option<Vec<(String, ListingEntry)>> {
        let Some(listing) = self.rawlist(remote, "-la") else {
            self.push_error(
                "dirlist",
                "cannot read remote folder list",
                Some(&format!("Cannot read remote folder \"{remote}\" contents")),
            );
            return None;
        };
        let lines = match listing {
            Listing::Immediate => Vec::new(),
            Listing::Lines(lines) => lines,
        };
        let mut out = Vec::new();
        for line in lines {
            if let ParseListingResult::Entry(entry) = self.parselisting(&line) {
                let name = entry_str(&entry, "name").to_owned();
                if name == "." || name == ".." {
                    continue;
                }
                if let Some((_, existing)) = out.iter_mut().find(|(k, _)| k == &name) {
                    *existing = entry;
                } else {
                    out.push((name, entry));
                }
            }
        }
        Some(out)
    }

    /// `ftp_base::glob_regexp( $pattern, $subject )`.
    pub fn glob_regexp(&self, pattern: &str, subject: &str) -> i64 {
        let quoted = wprs_php::pcre::preg_quote(pattern.as_bytes(), Some(b'/'));
        let mut pat = Vec::with_capacity(quoted.len() + 2);
        pat.push(b'/');
        pat.extend_from_slice(&quoted);
        pat.push(b'/');
        match wprs_php::pcre::preg_match(&pat, subject.as_bytes()) {
            Ok(Some(_)) => 1,
            _ => 0,
        }
    }

    /// `ftp_base::glob_pattern_match( $pattern, $subject )`.
    pub fn glob_pattern_match(&self, pattern: &str, subject: &str) -> i64 {
        let mut out = Vec::new();
        for chunk in pattern.split(';') {
            let mut p = chunk.to_owned();
            while p.contains("**") {
                p = p.replace("**", "*");
            }
            for ch in ["$", "^", ".", "{", "}", "(", ")", "[", "]", "|"] {
                p = p.replace(ch, &format!("\\{ch}"));
            }
            p = p
                .replace('?', ".{1,1}")
                .replace('*', ".*")
                .replace("*?", "*")
                .replace("?*", "*");
            out.push(p);
        }
        if out.len() == 1 {
            self.glob_regexp(&format!("^{}$", out[0]), subject)
        } else {
            0
        }
    }

    /// `ftp_base::glob( $pattern, $handle = null )`.
    pub fn glob(&self, pattern: &str, handle: Option<&[String]>) -> Option<Vec<String>> {
        let (path, pat) = if let Some(lastpos) = pattern.rfind('/') {
            let prefix_len = pattern.len().saturating_sub(lastpos + 1);
            (
                pattern.get(..prefix_len).unwrap_or("").to_owned(),
                &pattern[lastpos..],
            )
        } else {
            (
                std::env::current_dir()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                pattern,
            )
        };
        let mut output = Vec::new();
        if let Some(entries) = handle.filter(|h| !h.is_empty()) {
            for dir in entries {
                if self.glob_pattern_match(pat, dir) != 0 {
                    output.push(dir.clone());
                }
            }
        } else {
            let entries = std::fs::read_dir(&path).ok()?;
            for entry in entries.flatten() {
                if let Ok(name) = entry.file_name().into_string()
                    && self.glob_pattern_match(pat, &name) != 0
                {
                    output.push(name);
                }
            }
            output.sort();
        }
        if output.is_empty() {
            None
        } else {
            Some(output)
        }
    }

    pub fn send_msg(&mut self, message: &str, crlf: bool) -> bool {
        if self.verbose {
            let ending = if crlf { "\r\n" } else { "" };
            self.transport.message(&format!("{message}{ending}"));
        }
        true
    }

    pub fn set_type(&mut self, mode: i64) -> bool {
        let label = match mode {
            BINARY => "binary",
            ASCII => "ASCII",
            AUTO_ASCII => "auto ASCII",
            _ => {
                self.send_msg("Wrong type", true);
                return false;
            }
        };
        self.transfer_type = mode;
        self.send_msg(&format!("Transfer type: {label}"), true)
    }

    pub fn set_current_type(&mut self, mode: i64) -> bool {
        if !self.ready {
            return false;
        }
        let (mode, command) = if mode == BINARY {
            (BINARY, "TYPE I")
        } else {
            (ASCII, "TYPE A")
        };
        if self.current_type != Some(mode) {
            if !self.execute(command, "SetType") {
                return false;
            }
            self.current_type = Some(mode);
        }
        true
    }

    pub fn set_passive(&mut self, passive: Option<bool>) -> bool {
        self.passive = passive.unwrap_or(!self.passive);
        if !self.port_available && !self.passive {
            self.send_msg("Only passive connections available!", true);
            self.passive = true;
            return false;
        }
        self.send_msg(
            if self.passive {
                "Passive mode on"
            } else {
                "Passive mode off"
            },
            true,
        )
    }

    pub fn set_timeout(&mut self, seconds: i64) -> bool {
        self.timeout = seconds;
        self.send_msg(&format!("Timeout {seconds}"), true);
        !self.connected || self.transport.set_timeout(seconds)
    }

    pub fn quit(&mut self, force: bool) -> bool {
        if self.ready {
            if !self.command("QUIT", "_exec") && !force {
                return false;
            }
            self.ready = false;
            self.send_msg("Session finished", true);
        }
        if self.connected {
            self.transport.close();
            self.connected = false;
            self.send_msg("Socket closed", true);
        }
        true
    }

    pub fn login(&mut self, user: Option<&str>, password: Option<&str>) -> bool {
        let user = user.unwrap_or("anonymous");
        let password = password.unwrap_or("anon@anon.com");
        if !self.command(&format!("USER {user}"), "login") {
            return false;
        }
        if self.reply.code != 230 {
            let verb = if self.reply.code == 331 {
                "PASS"
            } else {
                "ACCT"
            };
            if !self.command(&format!("{verb} {password}"), "login") {
                return false;
            }
        }
        self.send_msg("Authentication succeeded", true);
        if self.features.is_empty() {
            if self.read_features() {
                let names: Vec<_> = self
                    .features
                    .iter()
                    .map(|(name, _)| name.as_str())
                    .collect();
                self.send_msg(&format!("Supported features: {}", names.join(", ")), true);
            } else {
                self.send_msg("Cannot get features list. All supported - disabled", true);
            }
        }
        true
    }

    pub fn pwd(&mut self) -> Option<&str> {
        self.command("PWD", "pwd").then(|| {
            let message = self.reply.message.as_str();
            reply_prefix(message)
                .and_then(|prefix| message[prefix.len()..].strip_prefix('"'))
                .and_then(|value| value.rsplit_once('"'))
                .filter(|(path, _)| !path.is_empty())
                .map_or(message, |(path, _)| path)
        })
    }

    pub fn cdup(&mut self) -> bool {
        self.command("CDUP", "cdup")
    }

    pub fn chdir(&mut self, path: &str) -> bool {
        self.command(&format!("CWD {path}"), "chdir")
    }

    pub fn rmdir(&mut self, path: &str) -> bool {
        self.command(&format!("RMD {path}"), "rmdir")
    }

    pub fn mkdir(&mut self, path: &str) -> bool {
        self.command(&format!("MKD {path}"), "mkdir")
    }

    pub fn rename(&mut self, from: &str, to: &str) -> bool {
        self.command(&format!("RNFR {from}"), "rename")
            && self.reply.code == 350
            && self.command(&format!("RNTO {to}"), "rename")
    }

    pub fn filesize(&mut self, path: &str) -> Option<&str> {
        if !self.has_feature("SIZE") {
            self.push_error("filesize", "not supported by server", None);
            return None;
        }
        self.command(&format!("SIZE {path}"), "filesize").then(|| {
            let message = self.reply.message.as_str();
            let Some(prefix) = reply_prefix(message) else {
                return message;
            };
            let value = &message[prefix.len()..];
            let digits = value.bytes().take_while(u8::is_ascii_digit).count();
            if digits == 0 {
                message
            } else {
                &value[..digits]
            }
        })
    }

    pub fn abort(&mut self) -> bool {
        if !self.execute("ABOR", "abort") {
            return false;
        }
        self.check_code()
            || (self.reply.code == 426 && self.read_reply("abort") && self.check_code())
    }

    pub fn systype(&mut self) -> Option<[Option<&str>; 2]> {
        self.command("SYST", "systype").then(|| {
            let mut fields = self.reply.message.split(' ');
            [fields.nth(1), fields.nth(1)]
        })
    }

    pub fn delete(&mut self, path: &str) -> bool {
        self.command(&format!("DELE {path}"), "delete")
    }

    pub fn site(&mut self, command: &str, action: &str) -> bool {
        self.command(&format!("SITE {command}"), action)
    }

    pub fn chmod(&mut self, path: &str, mode: i64) -> bool {
        self.site(&format!("CHMOD {mode:o} {path}"), "chmod")
    }

    pub fn restore(&mut self, offset: &str) -> bool {
        if !self.has_feature("REST") {
            self.push_error("restore", "not supported by server", None);
            return false;
        }
        if self.current_type != Some(BINARY) {
            self.push_error("restore", "cannot restore in ASCII mode", None);
            return false;
        }
        self.command(&format!("REST {offset}"), "restore")
    }

    pub fn read_features(&mut self) -> bool {
        if !self.command("FEAT", "features") {
            return false;
        }
        let (message, _) = wprs_php::pcre::preg_replace(
            br"/[0-9]{3}[ -].*[\r\n]+/",
            b"",
            self.reply.message.as_bytes(),
            None,
        )
        .expect("constant FTP reply pattern");
        let message = String::from_utf8(message).expect("the pattern removes whole characters");
        let mut features: Vec<(String, Vec<String>)> = Vec::new();
        for line in message.split(['\r', '\n']).filter(|line| !line.is_empty()) {
            let mut fields = php_trim(line).split(' ');
            let name = fields.next().unwrap_or_default().to_owned();
            let arguments = fields.map(str::to_owned).collect();
            if let Some((_, old)) = features.iter_mut().find(|(key, _)| *key == name) {
                *old = arguments;
            } else {
                features.push((name, arguments));
            }
        }
        self.features = features;
        true
    }

    pub fn rawlist(&mut self, path: &str, arguments: &str) -> Option<Listing> {
        self.list(&list_arguments(path, arguments), "LIST", "rawlist")
    }

    pub fn nlist(&mut self, path: &str, arguments: &str) -> Option<Listing> {
        self.list(&list_arguments(path, arguments), "NLST", "nlist")
    }

    pub fn is_exists(&mut self, path: &str) -> bool {
        self.file_exists(path)
    }

    pub fn file_exists(&mut self, path: &str) -> bool {
        let mut exists = false;
        if self.execute(&format!("RNFR {path}"), "rename") {
            exists = self.check_code();
            self.abort();
        }
        let state = if exists { "exists" } else { "does not exist" };
        self.send_msg(&format!("Remote file {path} {state}"), true);
        exists
    }

    pub fn check_code(&self) -> bool {
        (1..400).contains(&self.reply.code)
    }

    pub fn list(&mut self, arguments: &str, command: &str, action: &str) -> Option<Listing> {
        if !self.transport.prepare_data() {
            return None;
        }
        if !self.command(&format!("{command}{arguments}"), action) {
            self.transport.close_data();
            return None;
        }
        if self.reply.code >= 200 {
            return Some(Listing::Immediate);
        }
        let data = self.transport.read_data();
        self.transport.close_data();
        if !self.read_reply("_readmsg") || !self.check_code() {
            return None;
        }
        data.map(|data| {
            Listing::Lines(
                data.split(['\r', '\n'])
                    .filter(|line| !line.is_empty())
                    .map(str::to_owned)
                    .collect(),
            )
        })
    }

    pub fn push_error(&mut self, action: &str, message: &str, description: Option<&str>) -> usize {
        self.errors.push(FtpError {
            time: self.transport.timestamp(),
            action: action.to_owned(),
            message: message.to_owned(),
            description: description.map(str::to_owned),
        });
        let suffix = description
            .filter(|text| php_truthy(text))
            .map_or_else(String::new, |text| format!(" ({text})"));
        self.send_msg(&format!("{action}: {message}{suffix}"), true);
        self.errors.len()
    }

    pub fn pop_error(&mut self) -> Option<FtpError> {
        self.errors.pop()
    }

    fn has_feature(&self, name: &str) -> bool {
        self.features.iter().any(|(feature, _)| feature == name)
    }

    fn execute(&mut self, command: &str, action: &str) -> bool {
        let reply = self.transport.execute(command, action);
        self.accept_reply(reply)
    }

    fn command(&mut self, command: &str, action: &str) -> bool {
        self.execute(command, action) && self.check_code()
    }

    fn read_reply(&mut self, action: &str) -> bool {
        let reply = self.transport.read_reply(action);
        self.accept_reply(reply)
    }

    fn accept_reply(&mut self, reply: Option<Reply>) -> bool {
        if let Some(reply) = reply {
            self.reply = reply;
            true
        } else {
            false
        }
    }
}

fn reply_prefix(message: &str) -> Option<&str> {
    let prefix = message.get(..4)?;
    let bytes = prefix.as_bytes();
    (bytes[..3].iter().all(u8::is_ascii_digit) && bytes[3] == b' ').then_some(prefix)
}

fn php_truthy(text: &str) -> bool {
    !text.is_empty() && text != "0"
}

fn php_trim(text: &str) -> &str {
    text.trim_matches([' ', '\t', '\n', '\r', '\0', '\x0b'])
}

fn list_arguments(path: &str, arguments: &str) -> String {
    let mut result = String::new();
    for argument in [arguments, path]
        .into_iter()
        .filter(|text| php_truthy(text))
    {
        result.push(' ');
        result.push_str(argument);
    }
    result
}

fn os_full_name(code: &str) -> &'static str {
    match code {
        OS_WINDOWS => "WINDOWS",
        OS_MAC => "MACOS",
        _ => "UNIX",
    }
}

fn preg_split_spaces_no_empty(line: &str, limit: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = line;
    while !rest.is_empty() {
        rest = rest.trim_start_matches(' ');
        if rest.is_empty() {
            break;
        }
        if out.len() + 1 == limit {
            out.push(rest.to_owned());
            break;
        }
        if let Some(pos) = rest.find(' ') {
            out.push(rest[..pos].to_owned());
            rest = &rest[pos + 1..];
        } else {
            out.push(rest.to_owned());
            break;
        }
    }
    out
}

fn parse_leading_int(s: &str) -> Option<(i64, &str)> {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    let start = i;
    if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
        i += 1;
    }
    let digits_start = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == digits_start {
        return None;
    }
    let val = s[start..i].parse::<i64>().ok()?;
    Some((val, &s[i..]))
}

fn sscanf_3_int(s: &str, sep: char) -> (Option<i64>, Option<i64>, Option<i64>) {
    let Some((a, rest)) = parse_leading_int(s) else {
        return (None, None, None);
    };
    let Some(rest) = rest.strip_prefix(sep) else {
        return (Some(a), None, None);
    };
    let Some((b, rest)) = parse_leading_int(rest) else {
        return (Some(a), None, None);
    };
    let Some(rest) = rest.strip_prefix(sep) else {
        return (Some(a), Some(b), None);
    };
    let c = parse_leading_int(rest).map(|(v, _)| v);
    (Some(a), Some(b), c)
}

fn sscanf_2_int(s: &str, sep: char) -> (Option<i64>, Option<i64>) {
    let Some((a, rest)) = parse_leading_int(s) else {
        return (None, None);
    };
    let Some(rest) = rest.strip_prefix(sep) else {
        return (Some(a), None);
    };
    let b = parse_leading_int(rest).map(|(v, _)| v);
    (Some(a), b)
}

fn opt_int_val(v: Option<i64>) -> ListingVal {
    match v {
        Some(n) => ListingVal::Int(n),
        None => ListingVal::Null,
    }
}

fn parse_month_name(s: &str) -> Option<i64> {
    match s.to_ascii_lowercase().as_str() {
        "jan" | "january" => Some(1),
        "feb" | "february" => Some(2),
        "mar" | "march" => Some(3),
        "apr" | "april" => Some(4),
        "may" => Some(5),
        "jun" | "june" => Some(6),
        "jul" | "july" => Some(7),
        "aug" | "august" => Some(8),
        "sep" | "sept" | "september" => Some(9),
        "oct" | "october" => Some(10),
        "nov" | "november" => Some(11),
        "dec" | "december" => Some(12),
        _ => None,
    }
}

/// Howard Hinnant's civil-from-days / days-from-civil (proleptic Gregorian, UTC),
/// matching PHP's `mktime` in UTC including out-of-range month/day/hour rollover.
fn ymd_hms_to_unix(mut year: i64, mut month: i64, day: i64, hour: i64, min: i64, sec: i64) -> i64 {
    if month <= 0 || month > 12 {
        let adj = (month - 1).div_euclid(12);
        year += adj;
        month -= adj * 12;
    }
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m_adj = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * m_adj + 2) / 5 + 1 - 1; // 1st of month
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468 + (day - 1);
    days * 86_400 + hour * 3_600 + min * 60 + sec
}

fn unix_to_year_utc(ts: i64) -> i32 {
    let z = ts.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (y + i64::from(m <= 2)) as i32
}

fn entry_str<'a>(entry: &'a ListingEntry, key: &str) -> &'a str {
    entry
        .iter()
        .find(|(k, _)| k == key)
        .and_then(|(_, v)| match v {
            ListingVal::Str(s) => Some(s.as_str()),
            _ => None,
        })
        .unwrap_or("")
}

fn php_dirname(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return "/".to_owned();
    }
    match trimmed.rfind('/') {
        None => ".".to_owned(),
        Some(0) => "/".to_owned(),
        Some(pos) => trimmed[..pos].trim_end_matches('/').to_owned(),
    }
}
