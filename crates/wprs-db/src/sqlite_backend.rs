//! Embedded SQLite backend for `wprs-db` using `rusqlite` (bundled SQLite 3).
//!
//! Registers MySQL-compatible Rust scalar functions (`REGEXP`, `YEAR`, `MONTH`,
//! `DAYOFMONTH`, `WEEK`, `DATE_FORMAT`, `UNIX_TIMESTAMP`, `WPRS_DATE_ADD/SUB`,
//! `CONCAT`, `SUBSTRING`, `SUBSTRING_INDEX`, `LEFT`, `RIGHT`, `FIND_IN_SET`,
//! `NOW`, `UTC_TIMESTAMP`, `UUID`, `MD5`, `SHA2`, etc.) on every connection so
//! WordPress queries execute natively without external servers.

use crate::DbError;
use crate::dialect::{DatabaseDriver, TranslatedSql, translate};
use chrono::{Datelike, NaiveDate, NaiveDateTime, Timelike, Utc};
use md5::{Digest as _, Md5};
use regex::RegexBuilder;
use rusqlite::{
    Connection as RawSqlite, OpenFlags,
    functions::FunctionFlags,
    types::{Value as SqValue, ValueRef},
};
use sha2::{Sha256, Sha512};
use std::{
    path::Path,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

/// Backend-agnostic bound parameter.
#[derive(Debug, Clone)]
pub enum DbParam {
    #[allow(dead_code)]
    Null,
    Int(i64),
    Bytes(Vec<u8>),
    Text(String),
}

impl From<&[u8]> for DbParam {
    fn from(b: &[u8]) -> Self {
        Self::Bytes(b.to_vec())
    }
}
impl From<Vec<u8>> for DbParam {
    fn from(b: Vec<u8>) -> Self {
        Self::Bytes(b)
    }
}
impl From<&str> for DbParam {
    fn from(s: &str) -> Self {
        Self::Text(s.to_owned())
    }
}
impl From<String> for DbParam {
    fn from(s: String) -> Self {
        Self::Text(s)
    }
}
impl From<i64> for DbParam {
    fn from(n: i64) -> Self {
        Self::Int(n)
    }
}

/// Backend-agnostic query result matching `RawOutcome`.
#[derive(Debug, Clone, Default)]
pub struct QueryOutcome {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Option<Vec<u8>>>>,
    pub has_result_set: bool,
    pub affected: u64,
    pub insert_id: u64,
    pub found_rows: Option<u64>,
}

#[derive(Clone)]
pub struct SqlitePool {
    inner: Arc<SqlitePoolInner>,
}

struct SqlitePoolInner {
    uri: String,
    is_uri: bool,
    max_conns: usize,
    timeout: Duration,
    idle: Mutex<Vec<RawSqlite>>,
    checked_out: Mutex<usize>,
    available: Condvar,
    /// Anchor connection kept alive for shared in-memory databases (`:memory:`).
    _anchor: Option<Mutex<RawSqlite>>,
}

static MEM_DB_COUNTER: AtomicU64 = AtomicU64::new(1);

impl SqlitePool {
    pub fn new(path: &str, max_conns: usize, timeout: Duration) -> Result<Self, DbError> {
        let max_conns = max_conns.max(1);
        let (uri, is_uri, anchor) = if path == ":memory:" || path.is_empty() {
            let id = MEM_DB_COUNTER.fetch_add(1, Ordering::Relaxed);
            let uri = format!("file:wprs_mem_{id}?mode=memory&cache=shared");
            let anchor_conn = open_sqlite_conn(&uri, true)?;
            (uri, true, Some(Mutex::new(anchor_conn)))
        } else {
            if let Some(parent) = Path::new(path).parent()
                && !parent.as_os_str().is_empty()
            {
                let _ = std::fs::create_dir_all(parent);
            }
            // Validate we can open the file right now.
            let initial = open_sqlite_conn(path, false)?;
            let pool = Self {
                inner: Arc::new(SqlitePoolInner {
                    uri: path.to_owned(),
                    is_uri: false,
                    max_conns,
                    timeout,
                    idle: Mutex::new(vec![initial]),
                    checked_out: Mutex::new(0),
                    available: Condvar::new(),
                    _anchor: None,
                }),
            };
            return Ok(pool);
        };

        Ok(Self {
            inner: Arc::new(SqlitePoolInner {
                uri,
                is_uri,
                max_conns,
                timeout,
                idle: Mutex::new(Vec::new()),
                checked_out: Mutex::new(0),
                available: Condvar::new(),
                _anchor: anchor,
            }),
        })
    }

    pub fn get(&self) -> Result<SqlitePooledConn, DbError> {
        let deadline = std::time::Instant::now() + self.inner.timeout;
        let mut checked_out = self
            .inner
            .checked_out
            .lock()
            .map_err(|_| DbError::Connection)?;
        loop {
            if let Ok(mut idle) = self.inner.idle.lock()
                && let Some(conn) = idle.pop()
            {
                *checked_out += 1;
                return Ok(SqlitePooledConn {
                    conn: Some(conn),
                    pool: Arc::clone(&self.inner),
                });
            }
            if *checked_out < self.inner.max_conns {
                *checked_out += 1;
                drop(checked_out);
                match open_sqlite_conn(&self.inner.uri, self.inner.is_uri) {
                    Ok(conn) => {
                        return Ok(SqlitePooledConn {
                            conn: Some(conn),
                            pool: Arc::clone(&self.inner),
                        });
                    }
                    Err(e) => {
                        if let Ok(mut co) = self.inner.checked_out.lock() {
                            *co = co.saturating_sub(1);
                            self.inner.available.notify_one();
                        }
                        return Err(e);
                    }
                }
            }
            let now = std::time::Instant::now();
            if now >= deadline {
                return Err(DbError::Connection);
            }
            let (guard, wait_res) = self
                .inner
                .available
                .wait_timeout(checked_out, deadline - now)
                .map_err(|_| DbError::Connection)?;
            checked_out = guard;
            if wait_res.timed_out() {
                return Err(DbError::Connection);
            }
        }
    }
}

pub struct SqlitePooledConn {
    conn: Option<RawSqlite>,
    pool: Arc<SqlitePoolInner>,
}

impl Drop for SqlitePooledConn {
    fn drop(&mut self) {
        if let Some(conn) = self.conn.take() {
            // Roll back any lingering uncommitted transaction on dirty return.
            if !conn.is_autocommit() {
                let _ = conn.execute_batch("ROLLBACK");
            }
            if let Ok(mut idle) = self.pool.idle.lock() {
                idle.push(conn);
            }
        }
        if let Ok(mut co) = self.pool.checked_out.lock() {
            *co = co.saturating_sub(1);
            self.pool.available.notify_one();
        }
    }
}

impl SqlitePooledConn {
    pub fn execute_translated(
        &mut self,
        original_sql: &str,
        params: &[DbParam],
        last_found_rows: u64,
        last_insert_id: u64,
    ) -> Result<QueryOutcome, (u16, String)> {
        let translated = translate(original_sql, DatabaseDriver::Sqlite);
        match translated {
            TranslatedSql::FoundRows => Ok(QueryOutcome {
                columns: vec!["FOUND_ROWS()".to_owned()],
                rows: vec![vec![Some(last_found_rows.to_string().into_bytes())]],
                has_result_set: true,
                affected: 0,
                insert_id: last_insert_id,
                found_rows: None,
            }),
            TranslatedSql::LastInsertId { alias } => Ok(QueryOutcome {
                columns: vec![alias],
                rows: vec![vec![Some(last_insert_id.to_string().into_bytes())]],
                has_result_set: true,
                affected: 0,
                insert_id: last_insert_id,
                found_rows: None,
            }),
            TranslatedSql::Multi(stmts) => {
                let conn = self.conn.as_mut().ok_or((2006, "SQLite closed".into()))?;
                for stmt in stmts {
                    conn.execute(&stmt, []).map_err(map_sqlite_err)?;
                }
                Ok(QueryOutcome::default())
            }
            TranslatedSql::Statement {
                sql,
                found_rows_sql,
                ..
            } => {
                let conn = self.conn.as_mut().ok_or((2006, "SQLite closed".into()))?;
                let sq_params: Vec<SqValue> = params.iter().map(param_to_sqlite).collect();
                let mut outcome = run_single_sqlite(conn, &sql, &sq_params)?;
                if let Some(count_sql) = found_rows_sql {
                    let count_out = run_single_sqlite(conn, &count_sql, &sq_params)?;
                    let cnt = count_out
                        .rows
                        .first()
                        .and_then(|r| r.first())
                        .and_then(|v| v.as_deref())
                        .and_then(|b| std::str::from_utf8(b).ok())
                        .and_then(|s| s.parse::<u64>().ok())
                        .unwrap_or(0);
                    outcome.found_rows = Some(cnt);
                }
                Ok(outcome)
            }
        }
    }

    pub fn exec_raw_ddl(&mut self, sql: &str) -> Result<(), (u16, String)> {
        let conn = self.conn.as_mut().ok_or((2006, "SQLite closed".into()))?;
        conn.execute(sql, []).map_err(map_sqlite_err)?;
        Ok(())
    }
}

fn run_single_sqlite(
    conn: &mut RawSqlite,
    sql: &str,
    params: &[SqValue],
) -> Result<QueryOutcome, (u16, String)> {
    let mut stmt = conn.prepare_cached(sql).map_err(map_sqlite_err)?;
    let col_count = stmt.column_count();
    let param_refs = rusqlite::params_from_iter(params.iter());

    if col_count == 0 {
        let affected = stmt.execute(param_refs).map_err(map_sqlite_err)? as u64;
        let insert_id = if sql.trim_start().to_ascii_uppercase().starts_with("INSERT")
            || sql.trim_start().to_ascii_uppercase().starts_with("REPLACE")
        {
            conn.last_insert_rowid().max(0) as u64
        } else {
            0
        };
        return Ok(QueryOutcome {
            columns: Vec::new(),
            rows: Vec::new(),
            has_result_set: false,
            affected,
            insert_id,
            found_rows: None,
        });
    }

    let columns: Vec<String> = stmt.column_names().into_iter().map(str::to_owned).collect();
    let mut rows_iter = stmt.query(param_refs).map_err(map_sqlite_err)?;
    let mut rows = Vec::new();
    while let Some(row) = rows_iter.next().map_err(map_sqlite_err)? {
        let mut vals = Vec::with_capacity(col_count);
        for i in 0..col_count {
            let val_ref = row.get_ref(i).map_err(map_sqlite_err)?;
            vals.push(sqlite_val_to_bytes(val_ref));
        }
        rows.push(vals);
    }
    Ok(QueryOutcome {
        columns,
        rows,
        has_result_set: true,
        affected: 0,
        insert_id: 0,
        found_rows: None,
    })
}

fn param_to_sqlite(p: &DbParam) -> SqValue {
    match p {
        DbParam::Null => SqValue::Null,
        DbParam::Int(n) => SqValue::Integer(*n),
        DbParam::Text(s) => SqValue::Text(s.clone()),
        DbParam::Bytes(b) => match std::str::from_utf8(b) {
            Ok(s) => SqValue::Text(s.to_owned()),
            Err(_) => SqValue::Blob(b.clone()),
        },
    }
}

fn sqlite_val_to_bytes(v: ValueRef<'_>) -> Option<Vec<u8>> {
    match v {
        ValueRef::Null => None,
        ValueRef::Integer(n) => Some(n.to_string().into_bytes()),
        ValueRef::Real(f) => Some(f.to_string().into_bytes()),
        ValueRef::Text(b) => Some(b.to_vec()),
        ValueRef::Blob(b) => Some(b.to_vec()),
    }
}

fn map_sqlite_err(e: rusqlite::Error) -> (u16, String) {
    let code = match &e {
        rusqlite::Error::SqliteFailure(err, _) => match err.code {
            rusqlite::ErrorCode::ConstraintViolation => 1062, // MySQL ER_DUP_ENTRY
            rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked => 1205,
            _ => 1064,
        },
        _ => 1064,
    };
    (code, e.to_string())
}

fn open_sqlite_conn(path: &str, is_uri: bool) -> Result<RawSqlite, DbError> {
    let mut flags = OpenFlags::SQLITE_OPEN_READ_WRITE
        | OpenFlags::SQLITE_OPEN_CREATE
        | OpenFlags::SQLITE_OPEN_FULL_MUTEX;
    if is_uri {
        flags |= OpenFlags::SQLITE_OPEN_URI;
    }
    let conn = RawSqlite::open_with_flags(path, flags).map_err(|_| DbError::Connection)?;
    let _ = conn.busy_timeout(Duration::from_secs(10));
    let pragmas = if is_uri {
        "PRAGMA synchronous = NORMAL; PRAGMA temp_store = MEMORY; PRAGMA foreign_keys = OFF;"
    } else {
        "PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA temp_store = MEMORY; PRAGMA cache_size = -16000; PRAGMA foreign_keys = OFF;"
    };
    conn.execute_batch(pragmas)
        .map_err(|_| DbError::Connection)?;
    register_mysql_functions(&conn).map_err(|_| DbError::Connection)?;
    Ok(conn)
}

fn val_to_string(v: &rusqlite::types::ValueRef<'_>) -> Option<String> {
    match v {
        ValueRef::Null => None,
        ValueRef::Integer(n) => Some(n.to_string()),
        ValueRef::Real(f) => Some(f.to_string()),
        ValueRef::Text(b) => Some(String::from_utf8_lossy(b).into_owned()),
        ValueRef::Blob(b) => Some(String::from_utf8_lossy(b).into_owned()),
    }
}

fn parse_wp_datetime(s: &str) -> Option<(i32, u32, u32, u32, u32, u32)> {
    let t = s.trim();
    if t.len() == 8 && t.bytes().all(|b| b.is_ascii_digit()) {
        let y = t[0..4].parse().ok()?;
        let m = t[4..6].parse().ok()?;
        let d = t[6..8].parse().ok()?;
        return Some((y, m, d, 0, 0, 0));
    }
    if t.len() < 10 {
        return None;
    }
    let y = t.get(0..4)?.parse().ok()?;
    let m = t.get(5..7)?.parse().ok()?;
    let d = t.get(8..10)?.parse().ok()?;
    let hh = t.get(11..13).and_then(|v| v.parse().ok()).unwrap_or(0);
    let mm = t.get(14..16).and_then(|v| v.parse().ok()).unwrap_or(0);
    let ss = t.get(17..19).and_then(|v| v.parse().ok()).unwrap_or(0);
    Some((y, m, d, hh, mm, ss))
}

fn parse_naive_dt(s: &str) -> Option<NaiveDateTime> {
    let (y, m, d, hh, mm, ss) = parse_wp_datetime(s)?;
    if y == 0 || m == 0 || d == 0 {
        return None;
    }
    NaiveDate::from_ymd_opt(y, m, d)?.and_hms_opt(hh, mm, ss)
}

fn register_mysql_functions(conn: &RawSqlite) -> rusqlite::Result<()> {
    let det = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC;
    let utf8 = FunctionFlags::SQLITE_UTF8;

    // REGEXP(pattern, text) -> 1 or 0 (case-insensitive like MySQL default collation)
    conn.create_scalar_function("regexp", 2, det, |ctx| {
        let Some(pat) = val_to_string(&ctx.get_raw(0)) else {
            return Ok(SqValue::Null);
        };
        let Some(text) = val_to_string(&ctx.get_raw(1)) else {
            return Ok(SqValue::Null);
        };
        let matched = RegexBuilder::new(&pat)
            .case_insensitive(true)
            .build()
            .map(|re| re.is_match(&text))
            .unwrap_or(false);
        Ok(SqValue::Integer(i64::from(matched)))
    })?;

    // Date part extractors (preserve MySQL zero-date returning 0 cleanly!)
    conn.create_scalar_function("year", 1, det, |ctx| {
        let Some(s) = val_to_string(&ctx.get_raw(0)) else {
            return Ok(SqValue::Null);
        };
        Ok(parse_wp_datetime(&s)
            .map(|(y, ..)| SqValue::Integer(i64::from(y)))
            .unwrap_or(SqValue::Null))
    })?;
    conn.create_scalar_function("month", 1, det, |ctx| {
        let Some(s) = val_to_string(&ctx.get_raw(0)) else {
            return Ok(SqValue::Null);
        };
        Ok(parse_wp_datetime(&s)
            .map(|(_, m, ..)| SqValue::Integer(i64::from(m)))
            .unwrap_or(SqValue::Null))
    })?;
    for fname in ["dayofmonth", "day"] {
        conn.create_scalar_function(fname, 1, det, |ctx| {
            let Some(s) = val_to_string(&ctx.get_raw(0)) else {
                return Ok(SqValue::Null);
            };
            Ok(parse_wp_datetime(&s)
                .map(|(_, _, d, ..)| SqValue::Integer(i64::from(d)))
                .unwrap_or(SqValue::Null))
        })?;
    }
    conn.create_scalar_function("hour", 1, det, |ctx| {
        let Some(s) = val_to_string(&ctx.get_raw(0)) else {
            return Ok(SqValue::Null);
        };
        Ok(parse_wp_datetime(&s)
            .map(|(_, _, _, h, ..)| SqValue::Integer(i64::from(h)))
            .unwrap_or(SqValue::Null))
    })?;
    conn.create_scalar_function("minute", 1, det, |ctx| {
        let Some(s) = val_to_string(&ctx.get_raw(0)) else {
            return Ok(SqValue::Null);
        };
        Ok(parse_wp_datetime(&s)
            .map(|(_, _, _, _, m, _)| SqValue::Integer(i64::from(m)))
            .unwrap_or(SqValue::Null))
    })?;
    conn.create_scalar_function("second", 1, det, |ctx| {
        let Some(s) = val_to_string(&ctx.get_raw(0)) else {
            return Ok(SqValue::Null);
        };
        Ok(parse_wp_datetime(&s)
            .map(|(_, _, _, _, _, sec)| SqValue::Integer(i64::from(sec)))
            .unwrap_or(SqValue::Null))
    })?;
    conn.create_scalar_function("dayofweek", 1, det, |ctx| {
        let Some(s) = val_to_string(&ctx.get_raw(0)) else {
            return Ok(SqValue::Null);
        };
        // MySQL: 1 = Sunday .. 7 = Saturday
        Ok(parse_naive_dt(&s)
            .map(|dt| SqValue::Integer(i64::from(dt.weekday().num_days_from_sunday() + 1)))
            .unwrap_or(SqValue::Null))
    })?;
    conn.create_scalar_function("dayofyear", 1, det, |ctx| {
        let Some(s) = val_to_string(&ctx.get_raw(0)) else {
            return Ok(SqValue::Null);
        };
        Ok(parse_naive_dt(&s)
            .map(|dt| SqValue::Integer(i64::from(dt.ordinal())))
            .unwrap_or(SqValue::Null))
    })?;
    conn.create_scalar_function("week", -1, det, |ctx| {
        if ctx.is_empty() {
            return Ok(SqValue::Null);
        }
        let Some(s) = val_to_string(&ctx.get_raw(0)) else {
            return Ok(SqValue::Null);
        };
        let mode = if ctx.len() >= 2 {
            ctx.get::<i64>(1).unwrap_or(0)
        } else {
            0
        };
        let Some(dt) = parse_naive_dt(&s) else {
            return Ok(SqValue::Null);
        };
        let w = if mode == 1 || mode == 3 {
            i64::from(dt.iso_week().week())
        } else {
            // Sunday-first week number (0..53)
            let jan1 = NaiveDate::from_ymd_opt(dt.year(), 1, 1).unwrap();
            let offset = jan1.weekday().num_days_from_sunday() as i64;
            (i64::from(dt.ordinal()) + offset - 1) / 7
        };
        Ok(SqValue::Integer(w))
    })?;

    // DATE_FORMAT(dt, fmt)
    conn.create_scalar_function("date_format", 2, det, |ctx| {
        let Some(s) = val_to_string(&ctx.get_raw(0)) else {
            return Ok(SqValue::Null);
        };
        let Some(fmt) = val_to_string(&ctx.get_raw(1)) else {
            return Ok(SqValue::Null);
        };
        let Some((y, m, d, hh, mm, ss)) = parse_wp_datetime(&s) else {
            return Ok(SqValue::Null);
        };
        let mut out = String::with_capacity(fmt.len() + 8);
        let mut chars = fmt.chars();
        while let Some(c) = chars.next() {
            if c == '%'
                && let Some(spec) = chars.next()
            {
                match spec {
                    'Y' => out.push_str(&format!("{y:04}")),
                    'y' => out.push_str(&format!("{:02}", y % 100)),
                    'm' => out.push_str(&format!("{m:02}")),
                    'c' => out.push_str(&format!("{m}")),
                    'd' => out.push_str(&format!("{d:02}")),
                    'e' => out.push_str(&format!("{d}")),
                    'H' => out.push_str(&format!("{hh:02}")),
                    'i' => out.push_str(&format!("{mm:02}")),
                    's' | 'S' => out.push_str(&format!("{ss:02}")),
                    '%' => out.push('%'),
                    other => {
                        out.push('%');
                        out.push(other);
                    }
                }
            } else {
                out.push(c);
            }
        }
        Ok(SqValue::Text(out))
    })?;

    // UNIX_TIMESTAMP([dt])
    conn.create_scalar_function("unix_timestamp", -1, utf8, |ctx| {
        if ctx.is_empty() {
            return Ok(SqValue::Integer(Utc::now().timestamp()));
        }
        let Some(s) = val_to_string(&ctx.get_raw(0)) else {
            return Ok(SqValue::Null);
        };
        let ts = parse_naive_dt(&s)
            .map(|dt| dt.and_utc().timestamp())
            .unwrap_or(0);
        Ok(SqValue::Integer(ts))
    })?;

    // NOW(), UTC_TIMESTAMP(), CURDATE()
    conn.create_scalar_function("now", 0, utf8, |_| {
        Ok(SqValue::Text(
            Utc::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        ))
    })?;
    conn.create_scalar_function("utc_timestamp", 0, utf8, |_| {
        Ok(SqValue::Text(
            Utc::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        ))
    })?;
    conn.create_scalar_function("curdate", 0, utf8, |_| {
        Ok(SqValue::Text(Utc::now().format("%Y-%m-%d").to_string()))
    })?;

    // WPRS_DATE_ADD(dt, amount, unit) / WPRS_DATE_SUB(dt, amount, unit)
    for (fname, sign) in [("wprs_date_add", 1i64), ("wprs_date_sub", -1i64)] {
        conn.create_scalar_function(fname, 3, det, move |ctx| {
            let Some(s) = val_to_string(&ctx.get_raw(0)) else {
                return Ok(SqValue::Null);
            };
            let amount = ctx.get::<i64>(1).unwrap_or(0) * sign;
            let unit = val_to_string(&ctx.get_raw(2))
                .unwrap_or_default()
                .to_ascii_uppercase();
            let Some(dt) = parse_naive_dt(&s) else {
                return Ok(SqValue::Text(s));
            };
            let shifted = match unit.as_str() {
                "SECOND" | "SECONDS" => dt + chrono::Duration::seconds(amount),
                "MINUTE" | "MINUTES" => dt + chrono::Duration::minutes(amount),
                "HOUR" | "HOURS" => dt + chrono::Duration::hours(amount),
                "DAY" | "DAYS" => dt + chrono::Duration::days(amount),
                "WEEK" | "WEEKS" => dt + chrono::Duration::weeks(amount),
                "MONTH" | "MONTHS" => shift_months(dt, amount as i32),
                "YEAR" | "YEARS" => shift_months(dt, (amount * 12) as i32),
                _ => dt,
            };
            Ok(SqValue::Text(
                shifted.format("%Y-%m-%d %H:%M:%S").to_string(),
            ))
        })?;
    }

    // CONCAT(...) and CONCAT_WS(sep, ...)
    conn.create_scalar_function("concat", -1, det, |ctx| {
        let mut out = String::new();
        for i in 0..ctx.len() {
            let Some(s) = val_to_string(&ctx.get_raw(i)) else {
                return Ok(SqValue::Null);
            };
            out.push_str(&s);
        }
        Ok(SqValue::Text(out))
    })?;
    conn.create_scalar_function("concat_ws", -1, det, |ctx| {
        if ctx.is_empty() {
            return Ok(SqValue::Null);
        }
        let Some(sep) = val_to_string(&ctx.get_raw(0)) else {
            return Ok(SqValue::Null);
        };
        let mut parts = Vec::new();
        for i in 1..ctx.len() {
            if let Some(s) = val_to_string(&ctx.get_raw(i)) {
                parts.push(s);
            }
        }
        Ok(SqValue::Text(parts.join(&sep)))
    })?;

    // SUBSTRING / SUBSTR (1-based), SUBSTRING_INDEX, LEFT, RIGHT, CHAR_LENGTH, LOCATE
    conn.create_scalar_function("substring", -1, det, |ctx| {
        if ctx.len() < 2 {
            return Ok(SqValue::Null);
        }
        let Some(s) = val_to_string(&ctx.get_raw(0)) else {
            return Ok(SqValue::Null);
        };
        let pos = ctx.get::<i64>(1).unwrap_or(1);
        let chars: Vec<char> = s.chars().collect();
        let len = chars.len() as i64;
        let start = if pos > 0 {
            (pos - 1) as usize
        } else if pos < 0 {
            (len + pos).max(0) as usize
        } else {
            return Ok(SqValue::Text(String::new()));
        };
        if start >= chars.len() {
            return Ok(SqValue::Text(String::new()));
        }
        let end = if ctx.len() >= 3 {
            let take = ctx.get::<i64>(2).unwrap_or(0).max(0) as usize;
            (start + take).min(chars.len())
        } else {
            chars.len()
        };
        Ok(SqValue::Text(chars[start..end].iter().collect()))
    })?;
    conn.create_scalar_function("substring_index", 3, det, |ctx| {
        let Some(s) = val_to_string(&ctx.get_raw(0)) else {
            return Ok(SqValue::Null);
        };
        let Some(delim) = val_to_string(&ctx.get_raw(1)) else {
            return Ok(SqValue::Null);
        };
        let count = ctx.get::<i64>(2).unwrap_or(0);
        if delim.is_empty() || count == 0 {
            return Ok(SqValue::Text(String::new()));
        }
        let parts: Vec<&str> = s.split(&delim).collect();
        let res = if count > 0 {
            let take = (count as usize).min(parts.len());
            parts[..take].join(&delim)
        } else {
            let take = (count.unsigned_abs() as usize).min(parts.len());
            parts[parts.len() - take..].join(&delim)
        };
        Ok(SqValue::Text(res))
    })?;
    conn.create_scalar_function("left", 2, det, |ctx| {
        let Some(s) = val_to_string(&ctx.get_raw(0)) else {
            return Ok(SqValue::Null);
        };
        let n = ctx.get::<i64>(1).unwrap_or(0).max(0) as usize;
        Ok(SqValue::Text(s.chars().take(n).collect()))
    })?;
    conn.create_scalar_function("right", 2, det, |ctx| {
        let Some(s) = val_to_string(&ctx.get_raw(0)) else {
            return Ok(SqValue::Null);
        };
        let n = ctx.get::<i64>(1).unwrap_or(0).max(0) as usize;
        let chars: Vec<char> = s.chars().collect();
        let start = chars.len().saturating_sub(n);
        Ok(SqValue::Text(chars[start..].iter().collect()))
    })?;
    conn.create_scalar_function("char_length", 1, det, |ctx| {
        let Some(s) = val_to_string(&ctx.get_raw(0)) else {
            return Ok(SqValue::Null);
        };
        Ok(SqValue::Integer(s.chars().count() as i64))
    })?;
    conn.create_scalar_function("locate", -1, det, |ctx| {
        if ctx.len() < 2 {
            return Ok(SqValue::Null);
        }
        let Some(needle) = val_to_string(&ctx.get_raw(0)) else {
            return Ok(SqValue::Null);
        };
        let Some(haystack) = val_to_string(&ctx.get_raw(1)) else {
            return Ok(SqValue::Null);
        };
        let start = if ctx.len() >= 3 {
            (ctx.get::<i64>(2).unwrap_or(1) - 1).max(0) as usize
        } else {
            0
        };
        let sub: String = haystack.chars().skip(start).collect();
        let pos = sub
            .to_lowercase()
            .find(&needle.to_lowercase())
            .map(|bidx| sub[..bidx].chars().count() + start + 1)
            .unwrap_or(0);
        Ok(SqValue::Integer(pos as i64))
    })?;

    // FIND_IN_SET(needle, csv)
    conn.create_scalar_function("find_in_set", 2, det, |ctx| {
        let Some(needle) = val_to_string(&ctx.get_raw(0)) else {
            return Ok(SqValue::Null);
        };
        let Some(list) = val_to_string(&ctx.get_raw(1)) else {
            return Ok(SqValue::Null);
        };
        if list.is_empty() {
            return Ok(SqValue::Integer(0));
        }
        let pos = list
            .split(',')
            .position(|item| item.eq_ignore_ascii_case(&needle))
            .map(|idx| (idx + 1) as i64)
            .unwrap_or(0);
        Ok(SqValue::Integer(pos))
    })?;

    // UUID(), MD5(), SHA2(), DATABASE(), VERSION(), CURRENT_USER()
    conn.create_scalar_function("uuid", 0, utf8, |_| {
        let mut h = Sha256::new();
        h.update(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
                .to_le_bytes(),
        );
        h.update(MEM_DB_COUNTER.fetch_add(1, Ordering::Relaxed).to_le_bytes());
        let d = h.finalize();
        Ok(SqValue::Text(format!(
            "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
            d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7],
            d[8], d[9], d[10], d[11], d[12], d[13], d[14], d[15]
        )))
    })?;
    conn.create_scalar_function("md5", 1, det, |ctx| {
        let Some(s) = val_to_string(&ctx.get_raw(0)) else {
            return Ok(SqValue::Null);
        };
        let digest = Md5::digest(s.as_bytes());
        let mut hex = String::with_capacity(32);
        for b in digest {
            hex.push_str(&format!("{b:02x}"));
        }
        Ok(SqValue::Text(hex))
    })?;
    conn.create_scalar_function("sha2", 2, det, |ctx| {
        let Some(s) = val_to_string(&ctx.get_raw(0)) else {
            return Ok(SqValue::Null);
        };
        let bits = ctx.get::<i64>(1).unwrap_or(256);
        let hex = match bits {
            512 => {
                let d = Sha512::digest(s.as_bytes());
                d.iter().map(|b| format!("{b:02x}")).collect()
            }
            _ => {
                let d = Sha256::digest(s.as_bytes());
                d.iter().map(|b| format!("{b:02x}")).collect()
            }
        };
        Ok(SqValue::Text(hex))
    })?;
    conn.create_scalar_function("database", 0, det, |_| {
        Ok(SqValue::Text("sqlite".to_owned()))
    })?;
    conn.create_scalar_function("version", 0, det, |_| {
        Ok(SqValue::Text(format!("SQLite {}", rusqlite::version())))
    })?;
    conn.create_scalar_function("current_user", 0, det, |_| {
        Ok(SqValue::Text("sqlite@localhost".to_owned()))
    })?;

    Ok(())
}

fn shift_months(dt: NaiveDateTime, delta_months: i32) -> NaiveDateTime {
    let total = dt.year() * 12 + (dt.month() as i32 - 1) + delta_months;
    let new_year = total.div_euclid(12);
    let new_month = (total.rem_euclid(12) + 1) as u32;
    let mut day = dt.day();
    while day > 1 {
        if let Some(d) = NaiveDate::from_ymd_opt(new_year, new_month, day) {
            return d
                .and_hms_opt(dt.hour(), dt.minute(), dt.second())
                .unwrap_or(dt);
        }
        day -= 1;
    }
    NaiveDate::from_ymd_opt(new_year, new_month, 1)
        .and_then(|d| d.and_hms_opt(dt.hour(), dt.minute(), dt.second()))
        .unwrap_or(dt)
}
