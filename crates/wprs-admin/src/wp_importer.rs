//! `wp-admin/includes/class-wp-importer.php` — `WP_Importer` and `get_cli_args`.
//!
//! Ported from pinned WordPress 7.1.4.

use crate::upgrade_helpers::UpgradeDbContext;
use wprs_hooks::apply_filters;
use wprs_model::ModelError;
use wprs_php::{Key, PhpArray, Value};

fn key(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn str_val(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn sql_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            '\0' => out.push_str("\\0"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(c),
        }
    }
    out
}

fn php_int_cast(s: &str) -> i64 {
    Value::String(s.as_bytes().to_vec()).to_int()
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Port of `WP_Importer`.
#[derive(Debug, Default)]
pub struct WpImporter;

impl WpImporter {
    pub fn new() -> Self {
        Self
    }

    /// `WP_Importer::get_imported_posts()`.
    pub fn get_imported_posts<C: UpgradeDbContext>(
        &self,
        ctx: &mut C,
        importer_name: &str,
        blog_id: &str,
    ) -> Result<PhpArray, ModelError> {
        let postmeta = ctx.upgrade_table("postmeta")?;
        let meta_key = format!("{importer_name}_{blog_id}_permalink");
        let mut hashtable = PhpArray::new();
        let limit = 100usize;
        let mut offset = 0usize;

        loop {
            let rows = ctx.upgrade_query_rows(&format!(
                "SELECT post_id, meta_value FROM {postmeta} WHERE meta_key = '{}' LIMIT {offset},{limit}",
                sql_escape(&meta_key)
            ))?;
            let count = rows.len();
            offset += limit;
            for row in rows {
                let post_id = row
                    .first()
                    .and_then(|(_, v)| v.as_deref())
                    .map(|b| php_int_cast(&String::from_utf8_lossy(b)))
                    .unwrap_or(0);
                let meta_value = row
                    .get(1)
                    .and_then(|(_, v)| v.as_deref())
                    .map(|b| String::from_utf8_lossy(b).into_owned())
                    .unwrap_or_default();
                hashtable.insert(key(&meta_value), Value::Int(post_id));
            }
            if count < limit {
                break;
            }
        }
        Ok(hashtable)
    }

    /// `WP_Importer::count_imported_posts()`.
    pub fn count_imported_posts<C: UpgradeDbContext>(
        &self,
        ctx: &mut C,
        importer_name: &str,
        blog_id: &str,
    ) -> Result<i64, ModelError> {
        let postmeta = ctx.upgrade_table("postmeta")?;
        let meta_key = format!("{importer_name}_{blog_id}_permalink");
        let rows = ctx.upgrade_query_rows(&format!(
            "SELECT COUNT( post_id ) AS cnt FROM {postmeta} WHERE meta_key = '{}'",
            sql_escape(&meta_key)
        ))?;
        let cnt = rows
            .first()
            .and_then(|r| r.first())
            .and_then(|(_, v)| v.as_deref())
            .map(|b| php_int_cast(&String::from_utf8_lossy(b)))
            .unwrap_or(0);
        Ok(cnt)
    }

    /// `WP_Importer::get_imported_comments()`.
    pub fn get_imported_comments<C: UpgradeDbContext>(
        &self,
        ctx: &mut C,
        blog_id: &str,
    ) -> Result<PhpArray, ModelError> {
        let comments = ctx.upgrade_table("comments")?;
        let target_blog = php_int_cast(blog_id);
        let mut hashtable = PhpArray::new();
        let limit = 100usize;
        let mut offset = 0usize;

        loop {
            let rows = ctx.upgrade_query_rows(&format!(
                "SELECT comment_ID, comment_agent FROM {comments} LIMIT {offset},{limit}"
            ))?;
            let count = rows.len();
            offset += limit;
            for row in rows {
                let cid = row
                    .first()
                    .and_then(|(_, v)| v.as_deref())
                    .map(|b| php_int_cast(&String::from_utf8_lossy(b)))
                    .unwrap_or(0);
                let agent = row
                    .get(1)
                    .and_then(|(_, v)| v.as_deref())
                    .map(|b| String::from_utf8_lossy(b).into_owned())
                    .unwrap_or_default();
                let mut parts = agent.split('-');
                let agent_blog = parts.next().map(php_int_cast).unwrap_or(0);
                let source_cid = parts.next().map(php_int_cast).unwrap_or(0);
                if target_blog == agent_blog {
                    hashtable.insert(Key::Int(source_cid), Value::Int(cid));
                }
            }
            if count < limit {
                break;
            }
        }
        Ok(hashtable)
    }

    /// `WP_Importer::set_blog()` (single-site numeric ID path).
    pub fn set_blog(&self, blog_id: &Value) -> Result<i64, String> {
        let is_num = match blog_id {
            Value::Int(_) | Value::Float(_) => true,
            Value::String(b) => {
                let s = String::from_utf8_lossy(b).trim().to_owned();
                !s.is_empty() && (s.parse::<i64>().is_ok() || s.parse::<f64>().is_ok())
            }
            _ => false,
        };
        if is_num {
            Ok(blog_id.to_int())
        } else {
            let s = String::from_utf8_lossy(&blog_id.to_string_bytes()).into_owned();
            Err(format!("Error: can not determine blog_id from {s}"))
        }
    }

    /// `WP_Importer::set_user()`.
    pub fn set_user<C: UpgradeDbContext>(
        &self,
        ctx: &mut C,
        user_id: &Value,
    ) -> Result<Result<i64, String>, ModelError> {
        let is_num = match user_id {
            Value::Int(_) | Value::Float(_) => true,
            Value::String(b) => {
                let s = String::from_utf8_lossy(b).trim().to_owned();
                !s.is_empty() && (s.parse::<i64>().is_ok() || s.parse::<f64>().is_ok())
            }
            _ => false,
        };
        let resolved = if is_num {
            user_id.to_int()
        } else {
            let login = String::from_utf8_lossy(&user_id.to_string_bytes()).into_owned();
            let users = ctx.upgrade_table("users")?;
            let rows = ctx.upgrade_query_rows(&format!(
                "SELECT ID FROM {users} WHERE user_login = '{}' LIMIT 1",
                sql_escape(&login)
            ))?;
            rows.first()
                .and_then(|r| r.first())
                .and_then(|(_, v)| v.as_deref())
                .map(|b| php_int_cast(&String::from_utf8_lossy(b)))
                .unwrap_or(0)
        };
        if resolved <= 0 {
            return Ok(Err("Error: can not find user".to_owned()));
        }
        Ok(Ok(resolved))
    }

    /// `WP_Importer::cmpr_strlen()`.
    pub fn cmpr_strlen(&self, a: &str, b: &str) -> i64 {
        b.len() as i64 - a.len() as i64
    }

    /// `WP_Importer::bump_request_timeout()`.
    pub fn bump_request_timeout(&self, _val: i64) -> i64 {
        60
    }

    /// `WP_Importer::is_user_over_quota()` (single-site always false).
    pub fn is_user_over_quota(&self) -> bool {
        false
    }

    /// `WP_Importer::min_whitespace()`.
    pub fn min_whitespace(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut in_ws = false;
        for c in text.chars() {
            if matches!(c, '\r' | '\n' | '\t' | ' ') {
                if !in_ws {
                    out.push(' ');
                    in_ws = true;
                }
            } else {
                out.push(c);
                in_ws = false;
            }
        }
        out
    }

    /// `WP_Importer::stop_the_insanity()`.
    pub fn stop_the_insanity(&self, queries: &mut Vec<String>, actions: &mut PhpArray) {
        queries.clear();
        *actions = PhpArray::new();
    }

    /// `WP_Importer::get_page()` (fixture `pre_http_request` filter only; never hits network).
    pub fn get_page<C: UpgradeDbContext>(
        &self,
        ctx: &mut C,
        url: &str,
        username: &str,
        password: &str,
        head: bool,
    ) -> Value {
        let mut headers = PhpArray::new();
        if !username.is_empty() && !password.is_empty() {
            let creds = format!("{username}:{password}");
            headers.insert(
                key("Authorization"),
                str_val(&format!("Basic {}", base64_encode(creds.as_bytes()))),
            );
        }
        let mut args = PhpArray::new();
        args.insert(key("method"), str_val(if head { "HEAD" } else { "GET" }));
        args.insert(key("timeout"), Value::Int(self.bump_request_timeout(5)));
        args.insert(key("headers"), Value::Array(headers));

        let pre = apply_filters(
            ctx,
            "pre_http_request",
            Value::Bool(false),
            &[Value::Array(args), str_val(url)],
        );
        if !matches!(pre, Value::Bool(false)) {
            return pre;
        }
        let mut list = PhpArray::new();
        list.insert(Key::Int(0), str_val("HTTP requests are disabled offline."));
        let mut errs = PhpArray::new();
        errs.insert(key("http_request_failed"), Value::Array(list));
        let mut props = PhpArray::new();
        props.insert(key("errors"), Value::Array(errs));
        props.insert(key("error_data"), Value::Array(PhpArray::new()));
        Value::Object {
            class: "WP_Error".into(),
            properties: props,
        }
    }
}

/// `wp-admin/includes/class-wp-importer.php::get_cli_args()`.
pub fn get_cli_args(argv: &[String], param: &str, required: bool) -> Result<Value, String> {
    let mut out: PhpArray = PhpArray::new();
    let mut last_arg: Option<String> = None;

    for arg in argv.iter().skip(1) {
        if let Some(rest) = arg.strip_prefix("--")
            && !rest.is_empty()
        {
            let mut parts = rest.splitn(2, '=');
            let raw_k = parts.next().unwrap_or("");
            let cleaned_k: String = raw_k
                .chars()
                .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
                .collect();
            let val = match parts.next() {
                Some(v) => str_val(v),
                None => Value::Bool(true),
            };
            out.insert(key(&cleaned_k), val);
            last_arg = Some(cleaned_k);
        } else if let Some(rest) = arg.strip_prefix('-')
            && !rest.is_empty()
            && rest.chars().all(|c| c.is_ascii_alphanumeric())
        {
            let mut last_k = String::new();
            for ch in rest.chars() {
                last_k = ch.to_string();
                out.insert(key(&last_k), Value::Bool(true));
            }
            last_arg = Some(last_k);
        } else if let Some(ref lk) = last_arg {
            out.insert(key(lk), str_val(arg));
        }
    }

    if let Some(v) = out.get(&key(param)) {
        return Ok(v.clone());
    }
    if required {
        return Err(format!(
            "\"{param}\" parameter is required but was not specified\n"
        ));
    }
    Ok(Value::Null)
}
