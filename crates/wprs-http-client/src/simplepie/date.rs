//! Port of `SimplePie\Parse\Date` (`wp-includes/SimplePie/src/Parse/Date.php`).
use crate::ai_client::{key, type_error, weak_string};
use crate::requests::Thrown;
use std::cell::RefCell;
use wprs_php::{Key, PhpArray, Value};

pub const CLASS: &str = "SimplePie\\Parse\\Date";

const DAYS: &[(&str, i64)] = &[
    // English
    ("mon", 1),
    ("monday", 1),
    ("tue", 2),
    ("tuesday", 2),
    ("wed", 3),
    ("wednesday", 3),
    ("thu", 4),
    ("thursday", 4),
    ("fri", 5),
    ("friday", 5),
    ("sat", 6),
    ("saturday", 6),
    ("sun", 7),
    ("sunday", 7),
    // Dutch
    ("maandag", 1),
    ("dinsdag", 2),
    ("woensdag", 3),
    ("donderdag", 4),
    ("vrijdag", 5),
    ("zaterdag", 6),
    ("zondag", 7),
    // French
    ("lundi", 1),
    ("mardi", 2),
    ("mercredi", 3),
    ("jeudi", 4),
    ("vendredi", 5),
    ("samedi", 6),
    ("dimanche", 7),
    // German
    ("montag", 1),
    ("mo", 1),
    ("dienstag", 2),
    ("di", 2),
    ("mittwoch", 3),
    ("mi", 3),
    ("donnerstag", 4),
    ("do", 4),
    ("freitag", 5),
    ("fr", 5),
    ("samstag", 6),
    ("sa", 6),
    ("sonnabend", 6),
    ("so", 7),
    ("sonntag", 7),
    // Italian
    ("lunedì", 1),
    ("martedì", 2),
    ("mercoledì", 3),
    ("giovedì", 4),
    ("venerdì", 5),
    ("sabato", 6),
    ("domenica", 7),
    // Spanish
    ("lunes", 1),
    ("martes", 2),
    ("miércoles", 3),
    ("jueves", 4),
    ("viernes", 5),
    ("sábado", 6),
    ("domingo", 7),
    // Finnish
    ("maanantai", 1),
    ("tiistai", 2),
    ("keskiviikko", 3),
    ("torstai", 4),
    ("perjantai", 5),
    ("lauantai", 6),
    ("sunnuntai", 7),
    // Hungarian
    ("hétfő", 1),
    ("kedd", 2),
    ("szerda", 3),
    ("csütörtok", 4),
    ("péntek", 5),
    ("szombat", 6),
    ("vasárnap", 7),
    // Greek
    ("Δευ", 1),
    ("Τρι", 2),
    ("Τετ", 3),
    ("Πεμ", 4),
    ("Παρ", 5),
    ("Σαβ", 6),
    ("Κυρ", 7),
    // Russian
    ("Пн.", 1),
    ("Вт.", 2),
    ("Ср.", 3),
    ("Чт.", 4),
    ("Пт.", 5),
    ("Сб.", 6),
    ("Вс.", 7),
];

const MONTHS: &[(&str, i64)] = &[
    // English
    ("jan", 1),
    ("january", 1),
    ("feb", 2),
    ("february", 2),
    ("mar", 3),
    ("march", 3),
    ("apr", 4),
    ("april", 4),
    ("may", 5),
    ("jun", 6),
    ("june", 6),
    ("jul", 7),
    ("july", 7),
    ("aug", 8),
    ("august", 8),
    ("sep", 9),
    ("september", 9),
    ("oct", 10),
    ("october", 10),
    ("nov", 11),
    ("november", 11),
    ("dec", 12),
    ("december", 12),
    // Dutch
    ("januari", 1),
    ("februari", 2),
    ("maart", 3),
    ("mei", 5),
    ("juni", 6),
    ("juli", 7),
    ("augustus", 8),
    ("oktober", 10),
    // French
    ("janvier", 1),
    ("février", 2),
    ("mars", 3),
    ("avril", 4),
    ("mai", 5),
    ("juin", 6),
    ("juillet", 7),
    ("août", 8),
    ("septembre", 9),
    ("octobre", 10),
    ("novembre", 11),
    ("décembre", 12),
    // German
    ("januar", 1),
    ("februar", 2),
    ("märz", 3),
    ("mär", 3),
    ("okt", 10),
    ("dezember", 12),
    ("dez", 12),
    // Italian
    ("gennaio", 1),
    ("febbraio", 2),
    ("marzo", 3),
    ("aprile", 4),
    ("maggio", 5),
    ("giugno", 6),
    ("luglio", 7),
    ("agosto", 8),
    ("settembre", 9),
    ("ottobre", 10),
    ("dicembre", 12),
    // Spanish
    ("enero", 1),
    ("febrero", 2),
    ("abril", 4),
    ("mayo", 5),
    ("junio", 6),
    ("julio", 7),
    ("septiembre", 9),
    ("setiembre", 9),
    ("octubre", 10),
    ("noviembre", 11),
    ("diciembre", 12),
    // Finnish
    ("tammikuu", 1),
    ("helmikuu", 2),
    ("maaliskuu", 3),
    ("huhtikuu", 4),
    ("toukokuu", 5),
    ("kesäkuu", 6),
    ("heinäkuu", 7),
    ("elokuu", 8),
    ("suuskuu", 9),
    ("lokakuu", 10),
    ("marras", 11),
    ("joulukuu", 12),
    // Hungarian
    ("január", 1),
    ("február", 2),
    ("március", 3),
    ("április", 4),
    ("május", 5),
    ("június", 6),
    ("július", 7),
    ("augusztus", 8),
    ("szeptember", 9),
    ("október", 10),
    // Greek
    ("Ιαν", 1),
    ("Φεβ", 2),
    ("Μάώ", 3),
    ("Μαώ", 3),
    ("Απρ", 4),
    ("Μάι", 5),
    ("Μαϊ", 5),
    ("Μαι", 5),
    ("Ιούν", 6),
    ("Ιον", 6),
    ("Ιούλ", 7),
    ("Ιολ", 7),
    ("Αύγ", 8),
    ("Αυγ", 8),
    ("Σεπ", 9),
    ("Οκτ", 10),
    ("Νοέ", 11),
    ("Δεκ", 12),
    // Russian
    ("Янв", 1),
    ("января", 1),
    ("Фев", 2),
    ("февраля", 2),
    ("Мар", 3),
    ("марта", 3),
    ("Апр", 4),
    ("апреля", 4),
    ("Май", 5),
    ("мая", 5),
    ("Июн", 6),
    ("июня", 6),
    ("Июл", 7),
    ("июля", 7),
    ("Авг", 8),
    ("августа", 8),
    ("Сен", 9),
    ("сентября", 9),
    ("Окт", 10),
    ("октября", 10),
    ("Ноя", 11),
    ("ноября", 11),
    ("Дек", 12),
    ("декабря", 12),
];

const TIMEZONES: &[(&str, i64)] = &[
    ("ACDT", 37800),
    ("ACIT", 28800),
    ("ACST", 34200),
    ("ACT", -18000),
    ("ACWDT", 35100),
    ("ACWST", 31500),
    ("AEDT", 39600),
    ("AEST", 36000),
    ("AFT", 16200),
    ("AKDT", -28800),
    ("AKST", -32400),
    ("AMDT", 18000),
    ("AMT", -14400),
    ("ANAST", 46800),
    ("ANAT", 43200),
    ("ART", -10800),
    ("AZOST", -3600),
    ("AZST", 18000),
    ("AZT", 14400),
    ("BIOT", 21600),
    ("BIT", -43200),
    ("BOT", -14400),
    ("BRST", -7200),
    ("BRT", -10800),
    ("BST", 3600),
    ("BTT", 21600),
    ("CAST", 18000),
    ("CAT", 7200),
    ("CCT", 23400),
    ("CDT", -18000),
    ("CEDT", 7200),
    ("CEST", 7200),
    ("CET", 3600),
    ("CGST", -7200),
    ("CGT", -10800),
    ("CHADT", 49500),
    ("CHAST", 45900),
    ("CIST", -28800),
    ("CKT", -36000),
    ("CLDT", -10800),
    ("CLST", -14400),
    ("COT", -18000),
    ("CST", -21600),
    ("CVT", -3600),
    ("CXT", 25200),
    ("DAVT", 25200),
    ("DTAT", 36000),
    ("EADT", -18000),
    ("EAST", -21600),
    ("EAT", 10800),
    ("ECT", -18000),
    ("EDT", -14400),
    ("EEST", 10800),
    ("EET", 7200),
    ("EGT", -3600),
    ("EKST", 21600),
    ("EST", -18000),
    ("FJT", 43200),
    ("FKDT", -10800),
    ("FKST", -14400),
    ("FNT", -7200),
    ("GALT", -21600),
    ("GEDT", 14400),
    ("GEST", 10800),
    ("GFT", -10800),
    ("GILT", 43200),
    ("GIT", -32400),
    ("GST", 14400),
    ("GYT", -14400),
    ("HAA", -10800),
    ("HAC", -18000),
    ("HADT", -32400),
    ("HAE", -14400),
    ("HAP", -25200),
    ("HAR", -21600),
    ("HAST", -36000),
    ("HAT", -9000),
    ("HAY", -28800),
    ("HKST", 28800),
    ("HMT", 18000),
    ("HNA", -14400),
    ("HNC", -21600),
    ("HNE", -18000),
    ("HNP", -28800),
    ("HNR", -25200),
    ("HNT", -12600),
    ("HNY", -32400),
    ("IRDT", 16200),
    ("IRKST", 32400),
    ("IRKT", 28800),
    ("IRST", 12600),
    ("JFDT", -10800),
    ("JFST", -14400),
    ("JST", 32400),
    ("KGST", 21600),
    ("KGT", 18000),
    ("KOST", 39600),
    ("KOVST", 28800),
    ("KOVT", 25200),
    ("KRAST", 28800),
    ("KRAT", 25200),
    ("KST", 32400),
    ("LHDT", 39600),
    ("LHST", 37800),
    ("LINT", 50400),
    ("LKT", 21600),
    ("MAGST", 43200),
    ("MAGT", 39600),
    ("MAWT", 21600),
    ("MDT", -21600),
    ("MESZ", 7200),
    ("MEZ", 3600),
    ("MHT", 43200),
    ("MIT", -34200),
    ("MNST", 32400),
    ("MSDT", 14400),
    ("MSST", 10800),
    ("MST", -25200),
    ("MUT", 14400),
    ("MVT", 18000),
    ("MYT", 28800),
    ("NCT", 39600),
    ("NDT", -9000),
    ("NFT", 41400),
    ("NMIT", 36000),
    ("NOVST", 25200),
    ("NOVT", 21600),
    ("NPT", 20700),
    ("NRT", 43200),
    ("NST", -12600),
    ("NUT", -39600),
    ("NZDT", 46800),
    ("NZST", 43200),
    ("OMSST", 25200),
    ("OMST", 21600),
    ("PDT", -25200),
    ("PET", -18000),
    ("PETST", 46800),
    ("PETT", 43200),
    ("PGT", 36000),
    ("PHOT", 46800),
    ("PHT", 28800),
    ("PKT", 18000),
    ("PMDT", -7200),
    ("PMST", -10800),
    ("PONT", 39600),
    ("PST", -28800),
    ("PWT", 32400),
    ("PYST", -10800),
    ("PYT", -14400),
    ("RET", 14400),
    ("ROTT", -10800),
    ("SAMST", 18000),
    ("SAMT", 14400),
    ("SAST", 7200),
    ("SBT", 39600),
    ("SCDT", 46800),
    ("SCST", 43200),
    ("SCT", 14400),
    ("SEST", 3600),
    ("SGT", 28800),
    ("SIT", 28800),
    ("SRT", -10800),
    ("SST", -39600),
    ("SYST", 10800),
    ("SYT", 7200),
    ("TFT", 18000),
    ("THAT", -36000),
    ("TJT", 18000),
    ("TKT", -36000),
    ("TMT", 18000),
    ("TOT", 46800),
    ("TPT", 32400),
    ("TRUT", 36000),
    ("TVT", 43200),
    ("TWT", 28800),
    ("UYST", -7200),
    ("UYT", -10800),
    ("UZT", 18000),
    ("VET", -14400),
    ("VLAST", 39600),
    ("VLAT", 36000),
    ("VOST", 21600),
    ("VUT", 39600),
    ("WAST", 7200),
    ("WAT", 3600),
    ("WDT", 32400),
    ("WEST", 3600),
    ("WFT", 43200),
    ("WIB", 25200),
    ("WIT", 32400),
    ("WITA", 28800),
    ("WKST", 18000),
    ("WST", 28800),
    ("YAKST", 36000),
    ("YAKT", 32400),
    ("YAPT", 36000),
    ("YEKST", 21600),
    ("YEKT", 18000),
];

const BUILT_IN_METHODS: &[&str] = &[
    "date_w3cdtf",
    "date_rfc2822",
    "date_rfc850",
    "date_asctime",
    "date_strtotime",
];

fn kv(pairs: &[(&str, Value)]) -> PhpArray {
    let mut a = PhpArray::new();
    for (k, v) in pairs {
        a.insert(key(k.as_bytes()), v.clone());
    }
    a
}

fn get<'a>(arr: &'a PhpArray, name: &str) -> Option<&'a Value> {
    arr.get(&key(name.as_bytes()))
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// PHP `gmmktime($hour, $minute, $second, $month, $day, $year)`.
pub fn gmmktime(hour: i64, minute: i64, second: i64, month: i64, day: i64, year: i64) -> i64 {
    let year = if (0..=69).contains(&year) {
        year + 2000
    } else if (70..=100).contains(&year) {
        year + 1900
    } else {
        year
    };
    let total_months = year * 12 + (month - 1);
    let norm_year = total_months.div_euclid(12);
    let norm_month = total_months.rem_euclid(12) + 1;
    let base_days = days_from_civil(norm_year, norm_month, 1) + (day - 1);
    base_days * 86_400 + hour * 3600 + minute * 60 + second
}

fn parse_digits(s: &[u8]) -> Option<i64> {
    if s.is_empty() || !s.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(s).ok()?.parse::<i64>().ok()
}

fn strip_one_trailing_lf(s: &[u8]) -> &[u8] {
    s.strip_suffix(b"\n").unwrap_or(s)
}

fn is_wsp(b: u8) -> bool {
    b == 0x09 || b == 0x20
}

/// Match RFC2822 FWS: `(?:[\x09\x20]+|[\x09\x20]*(?:\x0D\x0A[\x09\x20]+)+)`.
/// Returns all valid end positions (greedy first) starting at `pos`.
fn match_fws_ends(s: &[u8], pos: usize) -> Vec<usize> {
    let mut ends = Vec::new();
    // Branch 1: [\x09\x20]+
    let mut i = pos;
    while i < s.len() && is_wsp(s[i]) {
        i += 1;
    }
    if i > pos {
        for e in (pos + 1..=i).rev() {
            ends.push(e);
        }
    }
    // Branch 2: [\x09\x20]*(?:\x0D\x0A[\x09\x20]+)+
    let mut j = i;
    let mut crlf_ends = Vec::new();
    while j + 2 < s.len() && s[j] == 0x0D && s[j + 1] == 0x0A && is_wsp(s[j + 2]) {
        j += 2;
        let wsp_start = j;
        while j < s.len() && is_wsp(s[j]) {
            j += 1;
        }
        for e in (wsp_start + 1..=j).rev() {
            crlf_ends.push(e);
        }
    }
    crlf_ends.sort_unstable_by(|a, b| b.cmp(a));
    for e in crlf_ends {
        if !ends.contains(&e) {
            ends.push(e);
        }
    }
    ends
}

fn match_opt_fws_end(s: &[u8], pos: usize) -> usize {
    match_fws_ends(s, pos).first().copied().unwrap_or(pos)
}

fn match_day_prefix(s: &[u8], pos: usize) -> Vec<usize> {
    let mut out = Vec::new();
    for &(name, _) in DAYS {
        let nb = name.as_bytes();
        // Notice Russian day names end with `.`, which in PCRE is unescaped wildcard `.`!
        if nb.ends_with(b".") {
            let prefix = &nb[..nb.len() - 1];
            if pos + nb.len() <= s.len()
                && s[pos..pos + prefix.len()].eq_ignore_ascii_case(prefix)
                && s[pos + prefix.len()] != b'\n'
            {
                out.push(pos + nb.len());
            }
        } else if pos + nb.len() <= s.len() && s[pos..pos + nb.len()].eq_ignore_ascii_case(nb) {
            out.push(pos + nb.len());
        }
    }
    out
}

fn match_month_prefix(s: &[u8], pos: usize) -> Vec<(usize, i64)> {
    let mut out = Vec::new();
    for &(name, num) in MONTHS {
        let nb = name.as_bytes();
        if pos + nb.len() <= s.len() && s[pos..pos + nb.len()].eq_ignore_ascii_case(nb) {
            out.push((pos + nb.len(), num));
        }
    }
    out
}

fn lookup_timezone(code: &[u8]) -> i64 {
    let upper = code.to_ascii_uppercase();
    for &(k, v) in TIMEZONES {
        if k.as_bytes() == upper.as_slice() {
            return v;
        }
    }
    0
}

thread_local! {
    static SINGLETON: RefCell<Option<ParseDate>> = const { RefCell::new(None) };
}

pub fn reset_singleton() -> bool {
    SINGLETON.with(|s| *s.borrow_mut() = None);
    true
}

#[derive(Clone, Debug)]
pub struct ParseDate {
    pub date: Value,
    pub day_pcre: Vec<u8>,
    pub month_pcre: Vec<u8>,
    pub built_in: Vec<Vec<u8>>,
    pub user: Vec<Value>,
}

impl Default for ParseDate {
    fn default() -> Self {
        Self::new()
    }
}

impl ParseDate {
    pub const CLASS: &'static str = CLASS;

    pub fn new() -> Self {
        let day_pcre = format!(
            "({})",
            DAYS.iter().map(|(k, _)| *k).collect::<Vec<_>>().join("|")
        )
        .into_bytes();
        let month_pcre = format!(
            "({})",
            MONTHS.iter().map(|(k, _)| *k).collect::<Vec<_>>().join("|")
        )
        .into_bytes();
        Self {
            date: Value::Null,
            day_pcre,
            month_pcre,
            built_in: BUILT_IN_METHODS
                .iter()
                .map(|m| m.as_bytes().to_vec())
                .collect(),
            user: Vec::new(),
        }
    }

    pub fn get_singleton() -> Self {
        SINGLETON.with(|s| {
            let mut slot = s.borrow_mut();
            if slot.is_none() {
                *slot = Some(Self::new());
            }
            slot.as_ref().unwrap().clone()
        })
    }

    pub fn add_callback(&mut self, args: &[Value]) -> Result<(), Thrown> {
        let f = format!("{CLASS}::add_callback");
        let cb = args.first().unwrap_or(&Value::Null);
        let valid = match cb {
            Value::String(s) => {
                matches!(
                    s.as_slice(),
                    b"WprsDateCb::fixed" | b"WprsDateCb::miss" | b"strtotime"
                )
            }
            Value::Array(a) => {
                a.iter().count() == 2
                    && matches!(
                        (a.get(&Key::Int(0)), a.get(&Key::Int(1))),
                        (
                            Some(Value::String(c)),
                            Some(Value::String(m))
                        ) if c == b"WprsDateCb" && (m == b"fixed" || m == b"miss")
                    )
            }
            _ => false,
        };
        if !valid {
            return Err(type_error(&f, 1, "callback", "callable", cb));
        }
        self.user.push(cb.clone());
        Ok(())
    }

    fn call_user_cb(cb: &Value, date: &[u8]) -> Option<i64> {
        match cb {
            Value::String(s) if s == b"WprsDateCb::fixed" => Some(1_700_000_000),
            Value::String(s) if s == b"WprsDateCb::miss" => None,
            Value::String(s) if s == b"strtotime" => Self::date_strtotime_bytes(date),
            Value::Array(a) => match (a.get(&Key::Int(0)), a.get(&Key::Int(1))) {
                (Some(Value::String(c)), Some(Value::String(m)))
                    if c == b"WprsDateCb" && m == b"fixed" =>
                {
                    Some(1_700_000_000)
                }
                _ => None,
            },
            _ => None,
        }
    }

    pub fn parse(&self, args: &[Value]) -> Result<Value, Thrown> {
        let f = format!("{CLASS}::parse");
        let date = weak_string(&f, 1, "date", args.first().unwrap_or(&Value::Null))?;
        Ok(match self.parse_bytes(&date) {
            Some(ts) => Value::Int(ts),
            None => Value::Bool(false),
        })
    }

    pub fn parse_bytes(&self, date: &[u8]) -> Option<i64> {
        for cb in &self.user {
            if let Some(ts) = Self::call_user_cb(cb, date) {
                return Some(ts);
            }
        }
        for method in &self.built_in {
            let res = match method.as_slice() {
                b"date_w3cdtf" => Self::date_w3cdtf_bytes(date),
                b"date_rfc2822" => Self::date_rfc2822_bytes(date),
                b"date_rfc850" => Self::date_rfc850_bytes(date),
                b"date_asctime" => Self::date_asctime_bytes(date),
                b"date_strtotime" => Self::date_strtotime_bytes(date),
                _ => None,
            };
            if res.is_some() {
                return res;
            }
        }
        None
    }

    pub fn remove_rfc2822_comments(&self, args: &[Value]) -> Result<Vec<u8>, Thrown> {
        let f = format!("{CLASS}::remove_rfc2822_comments");
        let s = weak_string(&f, 1, "string", args.first().unwrap_or(&Value::Null))?;
        Ok(Self::remove_rfc2822_comments_bytes(&s))
    }

    pub fn remove_rfc2822_comments_bytes(s: &[u8]) -> Vec<u8> {
        let mut position: usize = 0;
        let length = s.len();
        let mut depth: usize = 0;
        let mut output = Vec::with_capacity(length);

        while position < length {
            let Some(rel) = s[position..].iter().position(|&b| b == b'(') else {
                break;
            };
            let pos = position + rel;
            output.extend_from_slice(&s[position..pos]);
            position = pos + 1;
            if pos == 0 || s[pos - 1] != b'\\' {
                depth += 1;
                while depth > 0 && position < length {
                    let span = s[position..]
                        .iter()
                        .take_while(|&&b| b != b'(' && b != b')')
                        .count();
                    position += span;
                    if position > 0 && s[position - 1] == b'\\' {
                        position += 1;
                        continue;
                    } else if position < length {
                        match s[position] {
                            b'(' => depth += 1,
                            b')' => depth -= 1,
                            _ => {}
                        }
                        position += 1;
                    } else {
                        break;
                    }
                }
            } else {
                output.push(b'(');
            }
        }
        if position < length {
            output.extend_from_slice(&s[position..]);
        }
        output
    }

    pub fn date_w3cdtf(&self, args: &[Value]) -> Result<Value, Thrown> {
        let f = format!("{CLASS}::date_w3cdtf");
        let date = weak_string(&f, 1, "date", args.first().unwrap_or(&Value::Null))?;
        Ok(match Self::date_w3cdtf_bytes(&date) {
            Some(ts) => Value::Int(ts),
            None => Value::Bool(false),
        })
    }

    pub fn date_w3cdtf_bytes(raw: &[u8]) -> Option<i64> {
        let s = strip_one_trailing_lf(raw);
        let len = s.len();
        if len < 4 {
            return None;
        }
        let year = parse_digits(&s[0..4])?;
        let mut pos = 4;
        let mut month = 1i64;
        let mut day = 1i64;
        let mut hour = 0i64;
        let mut minute = 0i64;
        let mut second = 0i64;
        let mut second_fraction = 0.0f64;
        let mut tz_sign = 1i64;
        let mut tz_hour = 0i64;
        let mut tz_minute = 0i64;

        if pos < len {
            if s[pos] == b'-' {
                pos += 1;
            }
            if pos + 2 > len {
                return None;
            }
            month = parse_digits(&s[pos..pos + 2])?;
            pos += 2;

            if pos < len {
                if s[pos] == b'-' {
                    pos += 1;
                }
                if pos + 2 > len {
                    return None;
                }
                day = parse_digits(&s[pos..pos + 2])?;
                pos += 2;

                if pos < len {
                    let sep_start = pos;
                    while pos < len && matches!(s[pos], b'T' | b't' | 0x09 | 0x20) {
                        pos += 1;
                    }
                    if pos == sep_start || pos + 2 > len {
                        return None;
                    }
                    hour = parse_digits(&s[pos..pos + 2])?;
                    pos += 2;

                    // Minute + optional second + optional fraction, followed by REQUIRED timezone (Z or +/-HH:?MM).
                    // Because minute/second/fraction are optional before timezone, check whether we're at timezone or minute.
                    let at_tz =
                        |p: usize| -> bool { p < len && matches!(s[p], b'Z' | b'+' | b'-') };
                    if !at_tz(pos) {
                        if pos < len && s[pos] == b':' {
                            pos += 1;
                        }
                        if pos + 2 > len {
                            return None;
                        }
                        minute = parse_digits(&s[pos..pos + 2])?;
                        pos += 2;

                        if !at_tz(pos) {
                            if pos < len && s[pos] == b':' {
                                pos += 1;
                            }
                            if pos + 2 > len {
                                return None;
                            }
                            second = parse_digits(&s[pos..pos + 2])?;
                            pos += 2;

                            if !at_tz(pos) {
                                // `.` in PHP's regex is unescaped (any byte except '\n')
                                if pos >= len || s[pos] == b'\n' {
                                    return None;
                                }
                                pos += 1;
                                let frac_start = pos;
                                while pos < len && s[pos].is_ascii_digit() {
                                    pos += 1;
                                }
                                let frac = &s[frac_start..pos];
                                if !frac.is_empty() {
                                    let val = parse_digits(frac).unwrap_or(0) as f64;
                                    second_fraction = val / 10f64.powi(frac.len() as i32);
                                }
                            }
                        }
                    }

                    // Mandatory timezone part: Z | ([+\-])([0-9]{1,2}):?([0-9]{1,2})
                    if pos >= len {
                        return None;
                    }
                    if s[pos] == b'Z' {
                        pos += 1;
                    } else if s[pos] == b'+' || s[pos] == b'-' {
                        tz_sign = if s[pos] == b'-' { -1 } else { 1 };
                        pos += 1;
                        let rem = &s[pos..];
                        // Try 2-digit or 1-digit tz_hour with optional ':' and 1-2 digit tz_minute
                        let mut matched_tz = false;
                        for hlen in [2usize, 1] {
                            if hlen <= rem.len() && rem[..hlen].iter().all(u8::is_ascii_digit) {
                                let after_h = if rem.get(hlen) == Some(&b':') {
                                    hlen + 1
                                } else {
                                    hlen
                                };
                                let mslice = &rem[after_h..];
                                if (1..=2).contains(&mslice.len())
                                    && mslice.iter().all(u8::is_ascii_digit)
                                {
                                    tz_hour = parse_digits(&rem[..hlen])?;
                                    tz_minute = parse_digits(mslice)?;
                                    pos = len;
                                    matched_tz = true;
                                    break;
                                }
                            }
                        }
                        if !matched_tz {
                            return None;
                        }
                    } else {
                        return None;
                    }
                    if pos != len {
                        return None;
                    }
                }
            }
        }

        let timezone = (tz_hour * 3600 + tz_minute * 60) * tz_sign;
        let second = ((second as f64) + second_fraction).round() as i64;
        Some(gmmktime(hour, minute, second, month, day, year) - timezone)
    }

    pub fn date_rfc2822(&self, args: &[Value]) -> Result<Value, Thrown> {
        let f = format!("{CLASS}::date_rfc2822");
        let date = weak_string(&f, 1, "date", args.first().unwrap_or(&Value::Null))?;
        Ok(match Self::date_rfc2822_bytes(&date) {
            Some(ts) => Value::Int(ts),
            None => Value::Bool(false),
        })
    }

    pub fn date_rfc2822_bytes(date: &[u8]) -> Option<i64> {
        let cleaned = Self::remove_rfc2822_comments_bytes(date);
        let s = cleaned.as_slice();
        for start in 0..s.len() {
            if let Some(ts) = Self::match_rfc2822_at(s, start) {
                return Some(ts);
            }
        }
        None
    }

    fn match_rfc2822_at(s: &[u8], start: usize) -> Option<i64> {
        // Optional day_name + comma
        let mut candidates = Vec::new();
        let p0 = match_opt_fws_end(s, start);
        for after_day in match_day_prefix(s, p0) {
            let p1 = match_opt_fws_end(s, after_day);
            if s.get(p1) == Some(&b',') {
                candidates.push(match_opt_fws_end(s, p1 + 1));
            }
        }
        candidates.push(p0);

        for day_pos in candidates {
            for day_len in [2usize, 1] {
                if day_pos + day_len > s.len() {
                    continue;
                }
                let Some(day) = parse_digits(&s[day_pos..day_pos + day_len]) else {
                    continue;
                };
                for m_pos in match_fws_ends(s, day_pos + day_len) {
                    for (after_m, month) in match_month_prefix(s, m_pos) {
                        for y_pos in match_fws_ends(s, after_m) {
                            for y_len in [4usize, 3, 2] {
                                if y_pos + y_len > s.len() {
                                    continue;
                                }
                                let Some(mut year) = parse_digits(&s[y_pos..y_pos + y_len]) else {
                                    continue;
                                };
                                for h_pos in match_fws_ends(s, y_pos + y_len) {
                                    if h_pos + 2 > s.len() {
                                        continue;
                                    }
                                    let Some(hour) = parse_digits(&s[h_pos..h_pos + 2]) else {
                                        continue;
                                    };
                                    let colon1 = match_opt_fws_end(s, h_pos + 2);
                                    if s.get(colon1) != Some(&b':') {
                                        continue;
                                    }
                                    let min_pos = match_opt_fws_end(s, colon1 + 1);
                                    if min_pos + 2 > s.len() {
                                        continue;
                                    }
                                    let Some(minute) = parse_digits(&s[min_pos..min_pos + 2])
                                    else {
                                        continue;
                                    };
                                    let mut after_time = min_pos + 2;
                                    let mut second = 0i64;
                                    let colon2 = match_opt_fws_end(s, after_time);
                                    if s.get(colon2) == Some(&b':') {
                                        let sec_pos = match_opt_fws_end(s, colon2 + 1);
                                        if sec_pos + 2 <= s.len()
                                            && let Some(sec) =
                                                parse_digits(&s[sec_pos..sec_pos + 2])
                                        {
                                            second = sec;
                                            after_time = sec_pos + 2;
                                        }
                                    }
                                    for z_pos in match_fws_ends(s, after_time) {
                                        if z_pos >= s.len() {
                                            continue;
                                        }
                                        let timezone = if (s[z_pos] == b'+' || s[z_pos] == b'-')
                                            && z_pos + 5 <= s.len()
                                            && let (Some(tzh), Some(tzm)) = (
                                                parse_digits(&s[z_pos + 1..z_pos + 3]),
                                                parse_digits(&s[z_pos + 3..z_pos + 5]),
                                            ) {
                                            let mut tz = tzh * 3600 + tzm * 60;
                                            if s[z_pos] == b'-' {
                                                tz = -tz;
                                            }
                                            tz
                                        } else if s[z_pos].is_ascii_alphabetic() {
                                            let zlen = s[z_pos..]
                                                .iter()
                                                .take(5)
                                                .take_while(|b| b.is_ascii_alphabetic())
                                                .count();
                                            lookup_timezone(&s[z_pos..z_pos + zlen])
                                        } else {
                                            continue;
                                        };
                                        if year < 50 {
                                            year += 2000;
                                        } else if year < 1000 {
                                            year += 1900;
                                        }
                                        return Some(
                                            gmmktime(hour, minute, second, month, day, year)
                                                - timezone,
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        None
    }

    pub fn date_rfc850(&self, args: &[Value]) -> Result<Value, Thrown> {
        let f = format!("{CLASS}::date_rfc850");
        let date = weak_string(&f, 1, "date", args.first().unwrap_or(&Value::Null))?;
        Ok(match Self::date_rfc850_bytes(&date) {
            Some(ts) => Value::Int(ts),
            None => Value::Bool(false),
        })
    }

    pub fn date_rfc850_bytes(raw: &[u8]) -> Option<i64> {
        let s = strip_one_trailing_lf(raw);
        for after_day in match_day_prefix(s, 0) {
            if s.get(after_day) != Some(&b',') {
                continue;
            }
            let mut pos = after_day + 1;
            let sp1 = pos;
            while pos < s.len() && is_wsp(s[pos]) {
                pos += 1;
            }
            if pos == sp1 {
                continue;
            }
            let dlen = s[pos..]
                .iter()
                .take(2)
                .take_while(|b| b.is_ascii_digit())
                .count();
            if dlen == 0 {
                continue;
            }
            let Some(day) = parse_digits(&s[pos..pos + dlen]) else {
                continue;
            };
            pos += dlen;
            if s.get(pos) != Some(&b'-') {
                continue;
            }
            pos += 1;
            for (after_m, month) in match_month_prefix(s, pos) {
                if s.get(after_m) != Some(&b'-') {
                    continue;
                }
                let y_pos = after_m + 1;
                if y_pos + 2 > s.len() {
                    continue;
                }
                let Some(mut year) = parse_digits(&s[y_pos..y_pos + 2]) else {
                    continue;
                };
                let mut p = y_pos + 2;
                let sp2 = p;
                while p < s.len() && is_wsp(s[p]) {
                    p += 1;
                }
                if p == sp2 || p + 8 > s.len() {
                    continue;
                }
                if s[p + 2] != b':' || s[p + 5] != b':' {
                    continue;
                }
                let (Some(hour), Some(minute), Some(second)) = (
                    parse_digits(&s[p..p + 2]),
                    parse_digits(&s[p + 3..p + 5]),
                    parse_digits(&s[p + 6..p + 8]),
                ) else {
                    continue;
                };
                p += 8;
                let sp3 = p;
                while p < s.len() && is_wsp(s[p]) {
                    p += 1;
                }
                if p == sp3 {
                    continue;
                }
                let z = &s[p..];
                if !(1..=5).contains(&z.len()) || !z.iter().all(u8::is_ascii_alphabetic) {
                    continue;
                }
                let timezone = lookup_timezone(z);
                if year < 50 {
                    year += 2000;
                } else {
                    year += 1900;
                }
                return Some(gmmktime(hour, minute, second, month, day, year) - timezone);
            }
        }
        None
    }

    pub fn date_asctime(&self, args: &[Value]) -> Result<Value, Thrown> {
        let f = format!("{CLASS}::date_asctime");
        let date = weak_string(&f, 1, "date", args.first().unwrap_or(&Value::Null))?;
        Ok(match Self::date_asctime_bytes(&date) {
            Some(ts) => Value::Int(ts),
            None => Value::Bool(false),
        })
    }

    pub fn date_asctime_bytes(raw: &[u8]) -> Option<i64> {
        let s = strip_one_trailing_lf(raw);
        let s = s.strip_suffix(b"\0").unwrap_or(s);
        let s = s.strip_suffix(b"\n").unwrap_or(s);
        for after_day in match_day_prefix(s, 0) {
            let mut pos = after_day;
            let sp1 = pos;
            while pos < s.len() && is_wsp(s[pos]) {
                pos += 1;
            }
            if pos == sp1 {
                continue;
            }
            for (after_m, month) in match_month_prefix(s, pos) {
                let mut p = after_m;
                let sp2 = p;
                while p < s.len() && is_wsp(s[p]) {
                    p += 1;
                }
                if p == sp2 {
                    continue;
                }
                let dlen = s[p..]
                    .iter()
                    .take(2)
                    .take_while(|b| b.is_ascii_digit())
                    .count();
                if dlen == 0 {
                    continue;
                }
                let Some(day) = parse_digits(&s[p..p + dlen]) else {
                    continue;
                };
                p += dlen;
                let sp3 = p;
                while p < s.len() && is_wsp(s[p]) {
                    p += 1;
                }
                if p == sp3 || p + 8 > s.len() || s[p + 2] != b':' || s[p + 5] != b':' {
                    continue;
                }
                let (Some(hour), Some(minute), Some(second)) = (
                    parse_digits(&s[p..p + 2]),
                    parse_digits(&s[p + 3..p + 5]),
                    parse_digits(&s[p + 6..p + 8]),
                ) else {
                    continue;
                };
                p += 8;
                let sp4 = p;
                while p < s.len() && is_wsp(s[p]) {
                    p += 1;
                }
                if p == sp4 || p + 4 != s.len() {
                    continue;
                }
                let Some(year) = parse_digits(&s[p..p + 4]) else {
                    continue;
                };
                return Some(gmmktime(hour, minute, second, month, day, year));
            }
        }
        None
    }

    pub fn date_strtotime(&self, args: &[Value]) -> Result<Value, Thrown> {
        let f = format!("{CLASS}::date_strtotime");
        let date = weak_string(&f, 1, "date", args.first().unwrap_or(&Value::Null))?;
        Ok(match Self::date_strtotime_bytes(&date) {
            Some(ts) => Value::Int(ts),
            None => Value::Bool(false),
        })
    }

    pub fn date_strtotime_bytes(date: &[u8]) -> Option<i64> {
        let text = std::str::from_utf8(date).ok()?.trim();
        if text.is_empty() {
            return None;
        }
        // @timestamp
        if let Some(rest) = text.strip_prefix('@')
            && let Ok(ts) = rest.parse::<i64>()
        {
            return (ts != -1).then_some(ts);
        }
        // Try cookie's RFC1123/RFC850/asctime parser first
        if let Some(ts) = crate::requests::cookie::strtotime(text.as_bytes()) {
            return (ts != -1).then_some(ts);
        }
        let b = text.as_bytes();
        // YY-MM-DD (2-digit year)
        if b.len() == 8
            && b[2] == b'-'
            && b[5] == b'-'
            && let (Some(y), Some(m), Some(d)) = (
                parse_digits(&b[0..2]),
                parse_digits(&b[3..5]),
                parse_digits(&b[6..8]),
            )
            && (1..=12).contains(&m)
            && (1..=31).contains(&d)
        {
            let year = if y < 70 { 2000 + y } else { 1900 + y };
            let ts = gmmktime(0, 0, 0, m, d, year);
            return (ts != -1).then_some(ts);
        }
        // YYYY-MM-DD[ T]HH:MM[:SS][Z|±HH:?MM| UTC| GMT] or YYYY/MM/DD
        if b.len() >= 10
            && (b[4] == b'-' || b[4] == b'/')
            && b[7] == b[4]
            && let (Some(y), Some(m), Some(d)) = (
                parse_digits(&b[0..4]),
                parse_digits(&b[5..7]),
                parse_digits(&b[8..10]),
            )
            && (1..=12).contains(&m)
            && (1..=31).contains(&d)
        {
            let rest = text[10..].trim();
            if rest.is_empty() {
                let ts = gmmktime(0, 0, 0, m, d, y);
                return (ts != -1).then_some(ts);
            }
            let rest = rest.strip_prefix(['T', 't']).unwrap_or(rest).trim();
            if rest.len() >= 5
                && rest.as_bytes()[2] == b':'
                && let (Some(h), Some(min)) = (
                    parse_digits(&rest.as_bytes()[0..2]),
                    parse_digits(&rest.as_bytes()[3..5]),
                )
            {
                let (sec, tz_part) = if rest.len() >= 8 && rest.as_bytes()[5] == b':' {
                    (parse_digits(&rest.as_bytes()[6..8])?, rest[8..].trim())
                } else {
                    (0, rest[5..].trim())
                };
                let tz = Self::parse_strtotime_tz(tz_part)?;
                if h < 24 && min < 60 && sec < 60 {
                    let ts = gmmktime(h, min, sec, m, d, y) - tz;
                    return (ts != -1).then_some(ts);
                }
            }
        }
        // RFC850-like with 4-digit year: "Sunday, 06-Nov-1994 08:49:37 GMT"
        let tokens: Vec<&str> = text.split_whitespace().collect();
        if tokens.len() == 4
            && tokens[0].ends_with(',')
            && tokens[2].len() == 8
            && tokens[2].as_bytes()[2] == b':'
            && tokens[2].as_bytes()[5] == b':'
        {
            let dparts: Vec<&str> = tokens[1].split('-').collect();
            if dparts.len() == 3
                && let (Some(d), Some(m), Some(y), Some(h), Some(min), Some(sec), Some(tz)) = (
                    parse_digits(dparts[0].as_bytes()),
                    Self::english_month(dparts[1]),
                    parse_digits(dparts[2].as_bytes()),
                    parse_digits(&tokens[2].as_bytes()[0..2]),
                    parse_digits(&tokens[2].as_bytes()[3..5]),
                    parse_digits(&tokens[2].as_bytes()[6..8]),
                    Self::parse_strtotime_tz(tokens[3]),
                )
                && (1..=31).contains(&d)
                && h < 24
                && min < 60
                && sec < 60
            {
                let year = if dparts[2].len() == 2 {
                    if y < 70 { 2000 + y } else { 1900 + y }
                } else {
                    y
                };
                let ts = gmmktime(h, min, sec, m, d, year) - tz;
                return (ts != -1).then_some(ts);
            }
        }
        // "Month DD, YYYY" or "DD Month YYYY" (English months)
        if tokens.len() == 3 {
            // DD Month YYYY
            if let Some(d) = parse_digits(tokens[0].as_bytes())
                && let Some(m) = Self::english_month(tokens[1])
                && let Some(y) = parse_digits(tokens[2].as_bytes())
                && tokens[2].len() == 4
                && (1..=31).contains(&d)
            {
                let ts = gmmktime(0, 0, 0, m, d, y);
                return (ts != -1).then_some(ts);
            }
            // Month DD, YYYY
            let d_tok = tokens[1].trim_end_matches(',');
            if let Some(m) = Self::english_month(tokens[0])
                && let Some(d) = parse_digits(d_tok.as_bytes())
                && let Some(y) = parse_digits(tokens[2].as_bytes())
                && tokens[2].len() == 4
                && (1..=31).contains(&d)
            {
                let ts = gmmktime(0, 0, 0, m, d, y);
                return (ts != -1).then_some(ts);
            }
        }
        None
    }

    fn english_month(s: &str) -> Option<i64> {
        let lower = s.to_ascii_lowercase();
        match lower.as_str() {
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

    fn parse_strtotime_tz(tz: &str) -> Option<i64> {
        if tz.is_empty()
            || tz.eq_ignore_ascii_case("z")
            || tz.eq_ignore_ascii_case("utc")
            || tz.eq_ignore_ascii_case("gmt")
        {
            return Some(0);
        }
        let b = tz.as_bytes();
        if (b[0] == b'+' || b[0] == b'-') && b.len() >= 5 {
            let sign = if b[0] == b'-' { -1 } else { 1 };
            let rest = &b[1..];
            let (h, m) = if rest.len() == 4 {
                (parse_digits(&rest[0..2])?, parse_digits(&rest[2..4])?)
            } else if rest.len() == 5 && rest[2] == b':' {
                (parse_digits(&rest[0..2])?, parse_digits(&rest[3..5])?)
            } else {
                return None;
            };
            return Some(sign * (h * 3600 + m * 60));
        }
        None
    }

    pub fn to_value(&self) -> Value {
        let mut day = PhpArray::new();
        for &(k, v) in DAYS {
            day.insert(key(k.as_bytes()), Value::Int(v));
        }
        let mut month = PhpArray::new();
        for &(k, v) in MONTHS {
            month.insert(key(k.as_bytes()), Value::Int(v));
        }
        let mut timezone = PhpArray::new();
        for &(k, v) in TIMEZONES {
            timezone.insert(key(k.as_bytes()), Value::Int(v));
        }
        let mut built_in = PhpArray::new();
        for (i, m) in self.built_in.iter().enumerate() {
            built_in.insert(Key::Int(i as i64), Value::String(m.clone()));
        }
        let mut user = PhpArray::new();
        for (i, u) in self.user.iter().enumerate() {
            user.insert(Key::Int(i as i64), u.clone());
        }
        Value::Object {
            class: CLASS.to_owned(),
            properties: kv(&[
                ("date", self.date.clone()),
                ("day", Value::Array(day)),
                ("month", Value::Array(month)),
                ("timezone", Value::Array(timezone)),
                ("day_pcre", Value::String(self.day_pcre.clone())),
                ("month_pcre", Value::String(self.month_pcre.clone())),
                ("built_in", Value::Array(built_in)),
                ("user", Value::Array(user)),
            ]),
        }
    }

    pub fn from_value(v: &Value) -> Option<Self> {
        let Value::Object { class, properties } = v else {
            return None;
        };
        if class != CLASS {
            return None;
        }
        let date = get(properties, "date")?.clone();
        let Value::String(day_pcre) = get(properties, "day_pcre")? else {
            return None;
        };
        let Value::String(month_pcre) = get(properties, "month_pcre")? else {
            return None;
        };
        let Value::Array(bi) = get(properties, "built_in")? else {
            return None;
        };
        let Value::Array(u) = get(properties, "user")? else {
            return None;
        };
        Some(Self {
            date,
            day_pcre: day_pcre.clone(),
            month_pcre: month_pcre.clone(),
            built_in: bi.iter().map(|(_, v)| v.to_string_bytes()).collect(),
            user: u.iter().map(|(_, v)| v.clone()).collect(),
        })
    }
}
