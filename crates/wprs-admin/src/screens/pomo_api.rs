//! Port of WordPress `wp-includes/pomo/` classes:
//! - `entry.php` (`Translation_Entry`)
//! - `plural-forms.php` (`Plural_Forms`)
//! - `streams.php` (`POMO_Reader`, `POMO_FileReader`, `POMO_StringReader`,
//!   `POMO_CachedFileReader`, `POMO_CachedIntFileReader`)
//! - `translations.php` (`Translations`, `Gettext_Translations`, `NOOP_Translations`)
//! - `po.php` (`PO`)
//! - `mo.php` (`MO`)

#![allow(dead_code)]

use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};

pub const PO_MAX_LINE_LEN: usize = 79;

// ---------------------------------------------------------------------------
// wp-includes/pomo/entry.php — Translation_Entry
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TranslationEntry {
    pub is_plural: bool,
    pub context: Option<String>,
    pub singular: Option<String>,
    pub plural: Option<String>,
    pub translations: Vec<String>,
    pub translator_comments: String,
    pub extracted_comments: String,
    pub references: Vec<String>,
    pub flags: Vec<String>,
}

impl TranslationEntry {
    /// Port of `Translation_Entry::__construct`.
    pub fn new(
        singular: Option<&str>,
        plural: Option<&str>,
        translations: Vec<String>,
        context: Option<&str>,
    ) -> Self {
        let Some(s) = singular else {
            return Self::default();
        };
        let is_plural = plural.is_some_and(|p| !p.is_empty());
        Self {
            is_plural,
            context: context.map(String::from),
            singular: Some(s.to_string()),
            plural: plural.map(String::from),
            translations,
            translator_comments: String::new(),
            extracted_comments: String::new(),
            references: Vec::new(),
            flags: Vec::new(),
        }
    }

    /// Port of deprecated PHP4 constructor `Translation_Entry::Translation_Entry`.
    pub fn translation_entry_deprecated(
        singular: Option<&str>,
        plural: Option<&str>,
        translations: Vec<String>,
        context: Option<&str>,
    ) -> Self {
        Self::new(singular, plural, translations, context)
    }

    /// Port of `Translation_Entry::key`.
    pub fn key(&self) -> Option<String> {
        let singular = self.singular.as_deref()?;
        let raw = match self.context.as_deref() {
            Some(ctx) if !ctx.is_empty() => format!("{ctx}\x04{singular}"),
            _ => singular.to_string(),
        };
        Some(raw.replace("\r\n", "\n").replace('\r', "\n"))
    }

    /// Port of `Translation_Entry::merge_with`.
    pub fn merge_with(&mut self, other: &TranslationEntry) {
        for flag in &other.flags {
            if !self.flags.contains(flag) {
                self.flags.push(flag.clone());
            }
        }
        for r in &other.references {
            if !self.references.contains(r) {
                self.references.push(r.clone());
            }
        }
        if self.extracted_comments != other.extracted_comments {
            self.extracted_comments.push_str(&other.extracted_comments);
        }
    }
}

// ---------------------------------------------------------------------------
// wp-includes/pomo/plural-forms.php — Plural_Forms
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
enum PluralToken {
    Var,
    Value(i64),
    Op(String),
}

#[derive(Debug, Clone)]
enum StackVal {
    Int(i64),
    Bool(bool),
}

impl StackVal {
    fn as_int(&self) -> i64 {
        match *self {
            StackVal::Int(v) => v,
            StackVal::Bool(b) => i64::from(b),
        }
    }
    fn as_bool(&self) -> bool {
        match *self {
            StackVal::Int(v) => v != 0,
            StackVal::Bool(b) => b,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PluralForms {
    tokens: Vec<PluralToken>,
    cache: HashMap<i64, i64>,
}

impl PluralForms {
    const OP_CHARS: &'static str = "|&><!=%?:";

    fn op_precedence(op: &str) -> Option<u8> {
        match op {
            "%" => Some(6),
            "<" | "<=" | ">" | ">=" => Some(5),
            "==" | "!=" => Some(4),
            "&&" => Some(3),
            "||" => Some(2),
            "?:" | "?" => Some(1),
            "(" | ")" => Some(0),
            _ => None,
        }
    }

    /// Port of `Plural_Forms::__construct`.
    pub fn new(expr: &str) -> Result<Self, String> {
        let mut pf = Self {
            tokens: Vec::new(),
            cache: HashMap::new(),
        };
        pf.parse(expr)?;
        Ok(pf)
    }

    /// Port of `Plural_Forms::parse`.
    pub fn parse(&mut self, expr: &str) -> Result<(), String> {
        let bytes = expr.as_bytes();
        let len = bytes.len();
        let mut pos = 0;
        let mut output: Vec<PluralToken> = Vec::new();
        let mut stack: Vec<String> = Vec::new();

        while pos < len {
            let next = bytes[pos] as char;
            match next {
                ' ' | '\t' => pos += 1,
                'n' => {
                    output.push(PluralToken::Var);
                    pos += 1;
                }
                '(' => {
                    stack.push("(".to_string());
                    pos += 1;
                }
                ')' => {
                    let mut found = false;
                    while let Some(o2) = stack.last() {
                        if o2 != "(" {
                            output.push(PluralToken::Op(stack.pop().unwrap()));
                            continue;
                        }
                        stack.pop();
                        found = true;
                        break;
                    }
                    if !found {
                        return Err("Mismatched parentheses".to_string());
                    }
                    pos += 1;
                }
                '|' | '&' | '>' | '<' | '!' | '=' | '%' | '?' => {
                    let start = pos;
                    while pos < len && Self::OP_CHARS.contains(bytes[pos] as char) {
                        pos += 1;
                    }
                    let operator = &expr[start..pos];
                    let Some(prec) = Self::op_precedence(operator) else {
                        return Err(format!("Unknown operator \"{operator}\""));
                    };
                    while let Some(o2) = stack.last() {
                        let o2_prec = Self::op_precedence(o2).unwrap_or(0);
                        if operator == "?:" || operator == "?" {
                            if prec >= o2_prec {
                                break;
                            }
                        } else if prec > o2_prec {
                            break;
                        }
                        output.push(PluralToken::Op(stack.pop().unwrap()));
                    }
                    stack.push(operator.to_string());
                }
                ':' => {
                    let mut found = false;
                    while let Some(o2) = stack.last() {
                        if o2 != "?" {
                            output.push(PluralToken::Op(stack.pop().unwrap()));
                            continue;
                        }
                        if let Some(last) = stack.last_mut() {
                            *last = "?:".to_string();
                        }
                        found = true;
                        break;
                    }
                    if !found {
                        return Err("Missing starting \"?\" ternary operator".to_string());
                    }
                    pos += 1;
                }
                '0'..='9' => {
                    let start = pos;
                    while pos < len && bytes[pos].is_ascii_digit() {
                        pos += 1;
                    }
                    let val: i64 = expr[start..pos].parse().unwrap_or(0);
                    output.push(PluralToken::Value(val));
                }
                _ => return Err(format!("Unknown symbol \"{next}\"")),
            }
        }

        while let Some(o2) = stack.pop() {
            if o2 == "(" || o2 == ")" {
                return Err("Mismatched parentheses".to_string());
            }
            output.push(PluralToken::Op(o2));
        }

        self.tokens = output;
        Ok(())
    }

    /// Port of `Plural_Forms::get`.
    pub fn get(&mut self, num: i64) -> Result<i64, String> {
        if let Some(&v) = self.cache.get(&num) {
            return Ok(v);
        }
        let val = self.execute(num)?;
        self.cache.insert(num, val);
        Ok(val)
    }

    /// Port of `Plural_Forms::execute`.
    pub fn execute(&self, n: i64) -> Result<i64, String> {
        let mut stack: Vec<StackVal> = Vec::new();
        for tok in &self.tokens {
            match tok {
                PluralToken::Var => stack.push(StackVal::Int(n)),
                PluralToken::Value(v) => stack.push(StackVal::Int(*v)),
                PluralToken::Op(op) => match op.as_str() {
                    "%" => {
                        let v2 = stack.pop().ok_or("Stack underflow")?.as_int();
                        let v1 = stack.pop().ok_or("Stack underflow")?.as_int();
                        if v2 == 0 {
                            return Err("Division by zero".to_string());
                        }
                        stack.push(StackVal::Int(v1 % v2));
                    }
                    "||" => {
                        let v2 = stack.pop().ok_or("Stack underflow")?.as_bool();
                        let v1 = stack.pop().ok_or("Stack underflow")?.as_bool();
                        stack.push(StackVal::Bool(v1 || v2));
                    }
                    "&&" => {
                        let v2 = stack.pop().ok_or("Stack underflow")?.as_bool();
                        let v1 = stack.pop().ok_or("Stack underflow")?.as_bool();
                        stack.push(StackVal::Bool(v1 && v2));
                    }
                    "<" => {
                        let v2 = stack.pop().ok_or("Stack underflow")?.as_int();
                        let v1 = stack.pop().ok_or("Stack underflow")?.as_int();
                        stack.push(StackVal::Bool(v1 < v2));
                    }
                    "<=" => {
                        let v2 = stack.pop().ok_or("Stack underflow")?.as_int();
                        let v1 = stack.pop().ok_or("Stack underflow")?.as_int();
                        stack.push(StackVal::Bool(v1 <= v2));
                    }
                    ">" => {
                        let v2 = stack.pop().ok_or("Stack underflow")?.as_int();
                        let v1 = stack.pop().ok_or("Stack underflow")?.as_int();
                        stack.push(StackVal::Bool(v1 > v2));
                    }
                    ">=" => {
                        let v2 = stack.pop().ok_or("Stack underflow")?.as_int();
                        let v1 = stack.pop().ok_or("Stack underflow")?.as_int();
                        stack.push(StackVal::Bool(v1 >= v2));
                    }
                    "!=" => {
                        let v2 = stack.pop().ok_or("Stack underflow")?.as_int();
                        let v1 = stack.pop().ok_or("Stack underflow")?.as_int();
                        stack.push(StackVal::Bool(v1 != v2));
                    }
                    "==" => {
                        let v2 = stack.pop().ok_or("Stack underflow")?.as_int();
                        let v1 = stack.pop().ok_or("Stack underflow")?.as_int();
                        stack.push(StackVal::Bool(v1 == v2));
                    }
                    "?:" => {
                        let v3 = stack.pop().ok_or("Stack underflow")?;
                        let v2 = stack.pop().ok_or("Stack underflow")?;
                        let v1 = stack.pop().ok_or("Stack underflow")?;
                        stack.push(if v1.as_bool() { v2 } else { v3 });
                    }
                    _ => return Err(format!("Unknown operator \"{op}\"")),
                },
            }
        }
        if stack.len() != 1 {
            return Err("Too many values remaining on the stack".to_string());
        }
        Ok(stack[0].as_int())
    }
}

// ---------------------------------------------------------------------------
// wp-includes/pomo/streams.php — POMO_Reader & subclasses
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct PomoReader {
    pub endian: String,
    pub _pos: usize,
    pub is_overloaded: bool,
}

impl Default for PomoReader {
    fn default() -> Self {
        Self::new()
    }
}

impl PomoReader {
    /// Port of `POMO_Reader::__construct`.
    pub fn new() -> Self {
        Self {
            endian: "little".to_string(),
            _pos: 0,
            is_overloaded: false,
        }
    }

    /// Port of deprecated PHP4 constructor `POMO_Reader::POMO_Reader`.
    pub fn pomo_reader_deprecated() -> Self {
        Self::new()
    }

    /// Port of `POMO_Reader::setEndian`.
    pub fn set_endian(&mut self, endian: &str) {
        self.endian = endian.to_string();
    }

    /// Port of `POMO_Reader::readint32` over a provided 4-byte slice.
    pub fn decode_int32(&self, bytes: &[u8]) -> Option<u32> {
        if bytes.len() != 4 {
            return None;
        }
        let arr: [u8; 4] = bytes.try_into().ok()?;
        Some(if self.endian == "big" {
            u32::from_be_bytes(arr)
        } else {
            u32::from_le_bytes(arr)
        })
    }

    /// Port of `POMO_Reader::readint32array` over a byte slice.
    pub fn decode_int32array(&self, bytes: &[u8], count: usize) -> Option<Vec<u32>> {
        if bytes.len() != count * 4 {
            return None;
        }
        let mut out = Vec::with_capacity(count);
        for chunk in bytes.as_chunks::<4>().0 {
            out.push(self.decode_int32(chunk)?);
        }
        Some(out)
    }

    /// Port of `POMO_Reader::substr`.
    pub fn substr(&self, input: &[u8], start: usize, length: usize) -> Vec<u8> {
        if start >= input.len() {
            return Vec::new();
        }
        let end = start.saturating_add(length).min(input.len());
        input[start..end].to_vec()
    }

    /// Port of `POMO_Reader::strlen`.
    pub fn strlen(&self, input: &[u8]) -> usize {
        input.len()
    }

    /// Port of `POMO_Reader::str_split`.
    pub fn str_split(&self, input: &[u8], chunk_size: usize) -> Vec<Vec<u8>> {
        if chunk_size == 0 {
            return Vec::new();
        }
        input.chunks(chunk_size).map(|c| c.to_vec()).collect()
    }

    /// Port of `POMO_Reader::pos`.
    pub fn pos(&self) -> usize {
        self._pos
    }

    /// Port of `POMO_Reader::is_resource`.
    pub fn is_resource(&self) -> bool {
        true
    }

    /// Port of `POMO_Reader::close`.
    pub fn close(&mut self) -> bool {
        true
    }
}

pub struct PomoFileReader {
    pub base: PomoReader,
    file: Option<File>,
    eof: bool,
}

impl PomoFileReader {
    /// Port of `POMO_FileReader::__construct`.
    pub fn new(filename: &str) -> Self {
        Self {
            base: PomoReader::new(),
            file: File::open(filename).ok(),
            eof: false,
        }
    }

    /// Port of deprecated PHP4 constructor `POMO_FileReader::POMO_FileReader`.
    pub fn pomo_file_reader_deprecated(filename: &str) -> Self {
        Self::new(filename)
    }

    pub fn set_endian(&mut self, endian: &str) {
        self.base.set_endian(endian);
    }

    /// Port of `POMO_FileReader::read`.
    pub fn read(&mut self, bytes: usize) -> Option<Vec<u8>> {
        let f = self.file.as_mut()?;
        let mut buf = vec![0u8; bytes];
        let mut total = 0;
        while total < bytes {
            match f.read(&mut buf[total..]) {
                Ok(0) => {
                    self.eof = true;
                    break;
                }
                Ok(n) => total += n,
                Err(_) => return None,
            }
        }
        buf.truncate(total);
        self.base._pos += total;
        Some(buf)
    }

    /// Port of `POMO_Reader::readint32` on file reader.
    pub fn readint32(&mut self) -> Option<u32> {
        let b = self.read(4)?;
        self.base.decode_int32(&b)
    }

    /// Port of `POMO_Reader::readint32array` on file reader.
    pub fn readint32array(&mut self, count: usize) -> Option<Vec<u32>> {
        let b = self.read(count * 4)?;
        self.base.decode_int32array(&b, count)
    }

    /// Port of `POMO_FileReader::seekto`.
    pub fn seekto(&mut self, pos: usize) -> bool {
        let Some(f) = self.file.as_mut() else {
            return false;
        };
        if f.seek(SeekFrom::Start(pos as u64)).is_err() {
            return false;
        }
        self.base._pos = pos;
        self.eof = false;
        true
    }

    /// Port of `POMO_FileReader::is_resource`.
    pub fn is_resource(&self) -> bool {
        self.file.is_some()
    }

    /// Port of `POMO_FileReader::feof`.
    pub fn feof(&self) -> bool {
        self.eof
    }

    /// Port of `POMO_FileReader::close`.
    pub fn close(&mut self) -> bool {
        self.file.take().is_some()
    }

    /// Port of `POMO_FileReader::read_all`.
    pub fn read_all(&mut self) -> Vec<u8> {
        let Some(f) = self.file.as_mut() else {
            return Vec::new();
        };
        let mut buf = Vec::new();
        let _ = f.read_to_end(&mut buf);
        self.base._pos += buf.len();
        self.eof = true;
        buf
    }

    pub fn pos(&self) -> usize {
        self.base.pos()
    }
}

#[derive(Debug, Clone)]
pub struct PomoStringReader {
    pub base: PomoReader,
    pub _str: Vec<u8>,
}

impl PomoStringReader {
    /// Port of `POMO_StringReader::__construct`.
    pub fn new(data: Vec<u8>) -> Self {
        Self {
            base: PomoReader::new(),
            _str: data,
        }
    }

    /// Port of deprecated PHP4 constructor `POMO_StringReader::POMO_StringReader`.
    pub fn pomo_string_reader_deprecated(data: Vec<u8>) -> Self {
        Self::new(data)
    }

    pub fn set_endian(&mut self, endian: &str) {
        self.base.set_endian(endian);
    }

    /// Port of `POMO_StringReader::read`.
    pub fn read(&mut self, bytes: usize) -> Vec<u8> {
        let data = self.base.substr(&self._str, self.base._pos, bytes);
        self.base._pos = self.base._pos.saturating_add(bytes).min(self._str.len());
        data
    }

    pub fn readint32(&mut self) -> Option<u32> {
        let b = self.read(4);
        self.base.decode_int32(&b)
    }

    pub fn readint32array(&mut self, count: usize) -> Option<Vec<u32>> {
        let b = self.read(count * 4);
        self.base.decode_int32array(&b, count)
    }

    /// Port of `POMO_StringReader::seekto`.
    pub fn seekto(&mut self, pos: usize) -> usize {
        self.base._pos = pos.min(self._str.len());
        self.base._pos
    }

    /// Port of `POMO_StringReader::length`.
    pub fn length(&self) -> usize {
        self._str.len()
    }

    /// Port of `POMO_StringReader::read_all`.
    pub fn read_all(&self) -> Vec<u8> {
        self.base
            .substr(&self._str, self.base._pos, self._str.len())
    }

    pub fn pos(&self) -> usize {
        self.base.pos()
    }

    pub fn is_resource(&self) -> bool {
        true
    }

    pub fn close(&mut self) -> bool {
        true
    }
}

#[derive(Debug, Clone)]
pub struct PomoCachedFileReader {
    pub inner: PomoStringReader,
    pub loaded: bool,
}

impl PomoCachedFileReader {
    /// Port of `POMO_CachedFileReader::__construct`.
    pub fn new(filename: &str) -> Self {
        match std::fs::read(filename) {
            Ok(bytes) => Self {
                inner: PomoStringReader::new(bytes),
                loaded: true,
            },
            Err(_) => Self {
                inner: PomoStringReader::new(Vec::new()),
                loaded: false,
            },
        }
    }

    /// Port of deprecated PHP4 constructor `POMO_CachedFileReader::POMO_CachedFileReader`.
    pub fn pomo_cached_file_reader_deprecated(filename: &str) -> Self {
        Self::new(filename)
    }
}

#[derive(Debug, Clone)]
pub struct PomoCachedIntFileReader {
    pub inner: PomoCachedFileReader,
}

impl PomoCachedIntFileReader {
    /// Port of `POMO_CachedIntFileReader::__construct`.
    pub fn new(filename: &str) -> Self {
        Self {
            inner: PomoCachedFileReader::new(filename),
        }
    }

    /// Port of deprecated PHP4 constructor `POMO_CachedIntFileReader::POMO_CachedIntFileReader`.
    pub fn pomo_cached_int_file_reader_deprecated(filename: &str) -> Self {
        Self::new(filename)
    }
}

// ---------------------------------------------------------------------------
// wp-includes/pomo/translations.php — Translations, Gettext_Translations, NOOP_Translations
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct Translations {
    pub entries: BTreeMap<String, TranslationEntry>,
    pub headers: BTreeMap<String, String>,
}

impl Translations {
    pub fn new() -> Self {
        Self::default()
    }

    /// Port of `Translations::add_entry`.
    pub fn add_entry(&mut self, entry: TranslationEntry) -> bool {
        let Some(key) = entry.key() else {
            return false;
        };
        self.entries.insert(key, entry);
        true
    }

    /// Port of `Translations::add_entry_or_merge`.
    pub fn add_entry_or_merge(&mut self, entry: TranslationEntry) -> bool {
        let Some(key) = entry.key() else {
            return false;
        };
        if let Some(existing) = self.entries.get_mut(&key) {
            existing.merge_with(&entry);
        } else {
            self.entries.insert(key, entry);
        }
        true
    }

    /// Port of `Translations::set_header`.
    pub fn set_header(&mut self, header: &str, value: &str) {
        self.headers.insert(header.to_string(), value.to_string());
    }

    /// Port of `Translations::set_headers`.
    pub fn set_headers(&mut self, headers: &BTreeMap<String, String>) {
        for (k, v) in headers {
            self.set_header(k, v);
        }
    }

    /// Port of `Translations::get_header`.
    pub fn get_header(&self, header: &str) -> Option<&str> {
        self.headers.get(header).map(String::as_str)
    }

    /// Port of `Translations::translate_entry`.
    pub fn translate_entry(&self, entry: &TranslationEntry) -> Option<&TranslationEntry> {
        let key = entry.key()?;
        self.entries.get(&key)
    }

    /// Port of `Translations::translate`.
    pub fn translate(&self, singular: &str, context: Option<&str>) -> String {
        let probe = TranslationEntry::new(Some(singular), None, Vec::new(), context);
        if let Some(tr) = self.translate_entry(&probe)
            && !tr.translations.is_empty()
            && !tr.translations[0].is_empty()
        {
            return tr.translations[0].clone();
        }
        singular.to_string()
    }

    /// Port of `Translations::select_plural_form`.
    pub fn select_plural_form(&self, count: i64) -> usize {
        if count == 1 { 0 } else { 1 }
    }

    /// Port of `Translations::get_plural_forms_count`.
    pub fn get_plural_forms_count(&self) -> usize {
        2
    }

    /// Port of `Translations::translate_plural`.
    pub fn translate_plural(
        &self,
        singular: &str,
        plural: &str,
        count: i64,
        context: Option<&str>,
    ) -> String {
        let probe = TranslationEntry::new(Some(singular), Some(plural), Vec::new(), context);
        let index = self.select_plural_form(count);
        let total = self.get_plural_forms_count();
        if let Some(tr) = self.translate_entry(&probe)
            && index < total
            && let Some(t) = tr.translations.get(index)
        {
            return t.clone();
        }
        if count == 1 {
            singular.to_string()
        } else {
            plural.to_string()
        }
    }

    /// Port of `Translations::merge_with`.
    pub fn merge_with(&mut self, other: &Translations) {
        for entry in other.entries.values() {
            if let Some(key) = entry.key() {
                self.entries.insert(key, entry.clone());
            }
        }
    }

    /// Port of `Translations::merge_originals_with`.
    pub fn merge_originals_with(&mut self, other: &Translations) {
        for entry in other.entries.values() {
            if let Some(key) = entry.key() {
                if let Some(existing) = self.entries.get_mut(&key) {
                    existing.merge_with(entry);
                } else {
                    self.entries.insert(key, entry.clone());
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct GettextTranslations {
    pub base: Translations,
    pub _nplurals: usize,
    pub plural_forms: Option<PluralForms>,
}

impl Default for GettextTranslations {
    fn default() -> Self {
        Self::new()
    }
}

impl GettextTranslations {
    pub fn new() -> Self {
        Self {
            base: Translations::new(),
            _nplurals: 2,
            plural_forms: None,
        }
    }

    /// Port of `Gettext_Translations::gettext_select_plural_form`.
    pub fn gettext_select_plural_form(&mut self, count: i64) -> usize {
        if self.plural_forms.is_none() {
            let header = self.base.get_header("Plural-Forms").unwrap_or("");
            let (nplurals, expr) = Self::nplurals_and_expression_from_header(header);
            self._nplurals = nplurals;
            self.plural_forms = Some(Self::make_plural_form_function(nplurals, &expr));
        }
        self.plural_forms
            .as_mut()
            .and_then(|pf| pf.get(count).ok())
            .map(|v| v.max(0) as usize)
            .unwrap_or(if count == 1 { 0 } else { 1 })
    }

    /// Port of `Gettext_Translations::nplurals_and_expression_from_header`.
    pub fn nplurals_and_expression_from_header(header: &str) -> (usize, String) {
        let trimmed = header.trim_start();
        if let Some(rest) = trimmed.strip_prefix("nplurals") {
            let rest = rest.trim_start();
            if let Some(rest) = rest.strip_prefix('=') {
                let rest = rest.trim_start();
                let digits_len = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
                if digits_len > 0 {
                    let nplurals: usize = rest[..digits_len].parse().unwrap_or(2);
                    let rest = rest[digits_len..].trim_start();
                    if let Some(rest) = rest.strip_prefix(';')
                        && rest.starts_with(char::is_whitespace)
                    {
                        let rest = rest.trim_start();
                        if let Some(rest) = rest.strip_prefix("plural") {
                            let rest = rest.trim_start();
                            if let Some(rest) = rest.strip_prefix('=') {
                                let expr = rest.trim();
                                if !expr.is_empty() {
                                    return (nplurals, expr.to_string());
                                }
                            }
                        }
                    }
                }
            }
        }
        (2, "n != 1".to_string())
    }

    /// Port of `Gettext_Translations::make_plural_form_function`.
    pub fn make_plural_form_function(_nplurals: usize, expression: &str) -> PluralForms {
        PluralForms::new(expression.trim_end_matches(';'))
            .unwrap_or_else(|_| PluralForms::new("n != 1").unwrap())
    }

    /// Port of deprecated `Gettext_Translations::parenthesize_plural_exression`.
    pub fn parenthesize_plural_exression(expression: &str) -> String {
        let mut expr = expression.to_string();
        expr.push(';');
        let mut res = String::new();
        let mut depth = 0usize;
        for ch in expr.chars() {
            match ch {
                '?' => {
                    res.push_str(" ? (");
                    depth += 1;
                }
                ':' => res.push_str(") : ("),
                ';' => {
                    for _ in 0..depth {
                        res.push(')');
                    }
                    res.push(';');
                    depth = 0;
                }
                _ => res.push(ch),
            }
        }
        res.trim_end_matches(';').to_string()
    }

    /// Port of `Gettext_Translations::make_headers`.
    pub fn make_headers(translation: &str) -> BTreeMap<String, String> {
        let mut headers = BTreeMap::new();
        let normalized = translation.replace("\\n", "\n");
        for line in normalized.split('\n') {
            if let Some((k, v)) = line.split_once(':') {
                headers.insert(k.trim().to_string(), v.trim().to_string());
            }
        }
        headers
    }

    /// Port of `Gettext_Translations::set_header`.
    pub fn set_header(&mut self, header: &str, value: &str) {
        self.base.set_header(header, value);
        if header == "Plural-Forms" {
            let (nplurals, expr) = Self::nplurals_and_expression_from_header(value);
            self._nplurals = nplurals;
            self.plural_forms = Some(Self::make_plural_form_function(nplurals, &expr));
        }
    }

    pub fn set_headers(&mut self, headers: &BTreeMap<String, String>) {
        for (k, v) in headers {
            self.set_header(k, v);
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct NoopTranslations {
    pub entries: BTreeMap<String, TranslationEntry>,
    pub headers: BTreeMap<String, String>,
}

impl NoopTranslations {
    pub fn new() -> Self {
        Self::default()
    }

    /// Port of `NOOP_Translations::add_entry`.
    pub fn add_entry(&mut self, _entry: TranslationEntry) -> bool {
        true
    }

    /// Port of `NOOP_Translations::set_header`.
    pub fn set_header(&mut self, _header: &str, _value: &str) {}

    /// Port of `NOOP_Translations::set_headers`.
    pub fn set_headers(&mut self, _headers: &BTreeMap<String, String>) {}

    /// Port of `NOOP_Translations::get_header`.
    pub fn get_header(&self, _header: &str) -> Option<&str> {
        None
    }

    /// Port of `NOOP_Translations::translate_entry`.
    pub fn translate_entry(&self, _entry: &TranslationEntry) -> Option<&TranslationEntry> {
        None
    }

    /// Port of `NOOP_Translations::translate`.
    pub fn translate(&self, singular: &str, _context: Option<&str>) -> String {
        singular.to_string()
    }

    /// Port of `NOOP_Translations::select_plural_form`.
    pub fn select_plural_form(&self, count: i64) -> usize {
        if count == 1 { 0 } else { 1 }
    }

    /// Port of `NOOP_Translations::get_plural_forms_count`.
    pub fn get_plural_forms_count(&self) -> usize {
        2
    }

    /// Port of `NOOP_Translations::translate_plural`.
    pub fn translate_plural(
        &self,
        singular: &str,
        plural: &str,
        count: i64,
        _context: Option<&str>,
    ) -> String {
        if count == 1 {
            singular.to_string()
        } else {
            plural.to_string()
        }
    }

    /// Port of `NOOP_Translations::merge_with`.
    pub fn merge_with(&mut self, _other: &Translations) {}
}

// ---------------------------------------------------------------------------
// wp-includes/pomo/po.php — PO
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct Po {
    pub gettext: GettextTranslations,
    pub comments_before_headers: String,
    pub header_order: Vec<String>,
    pub entry_order: Vec<String>,
    last_line: String,
    use_last_line: bool,
}

impl Po {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_header(&mut self, header: &str, value: &str) {
        if !self.header_order.iter().any(|k| k == header) {
            self.header_order.push(header.to_string());
        }
        self.gettext.set_header(header, value);
    }

    pub fn set_headers(&mut self, headers: &BTreeMap<String, String>) {
        for (k, v) in headers {
            self.set_header(k, v);
        }
    }

    pub fn add_entry(&mut self, entry: TranslationEntry) -> bool {
        let Some(key) = entry.key() else {
            return false;
        };
        if !self.entry_order.iter().any(|k| k == &key) {
            self.entry_order.push(key);
        }
        self.gettext.base.add_entry(entry)
    }

    /// Port of `PO::set_comment_before_headers`.
    pub fn set_comment_before_headers(&mut self, text: &str) {
        self.comments_before_headers = text.to_string();
    }

    /// Port of `PO::export_headers`.
    pub fn export_headers(&self) -> String {
        let mut header_string = String::new();
        for header in &self.header_order {
            if let Some(val) = self.gettext.base.headers.get(header) {
                header_string.push_str(&format!("{header}: {val}\n"));
            }
        }
        for (header, val) in &self.gettext.base.headers {
            if !self.header_order.iter().any(|k| k == header) {
                header_string.push_str(&format!("{header}: {val}\n"));
            }
        }
        let poified = Self::poify(&header_string);
        let before = if !self.comments_before_headers.is_empty() {
            let trimmed = self.comments_before_headers.trim_end();
            Self::prepend_each_line(&format!("{trimmed}\n"), "# ")
        } else {
            String::new()
        };
        format!("{before}msgid \"\"\nmsgstr {poified}")
            .trim_end()
            .to_string()
    }

    /// Port of `PO::export_entries`.
    pub fn export_entries(&self) -> String {
        let mut parts = Vec::new();
        for key in &self.entry_order {
            if let Some(entry) = self.gettext.base.entries.get(key)
                && let Some(s) = Self::export_entry(entry)
            {
                parts.push(s);
            }
        }
        for (key, entry) in &self.gettext.base.entries {
            if !self.entry_order.iter().any(|k| k == key)
                && let Some(s) = Self::export_entry(entry)
            {
                parts.push(s);
            }
        }
        parts.join("\n\n")
    }

    /// Port of `PO::export`.
    pub fn export(&self, include_headers: bool) -> String {
        let mut res = String::new();
        if include_headers {
            res.push_str(&self.export_headers());
            res.push_str("\n\n");
        }
        res.push_str(&self.export_entries());
        res
    }

    /// Port of `PO::export_to_file`.
    pub fn export_to_file(&self, filename: &str, include_headers: bool) -> bool {
        let Ok(mut fh) = File::create(filename) else {
            return false;
        };
        fh.write_all(self.export(include_headers).as_bytes())
            .is_ok()
    }

    /// Port of `PO::poify`.
    pub fn poify(input_string: &str) -> String {
        let escaped = input_string
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\t', "\\t");
        let joined = escaped.split('\n').collect::<Vec<_>>().join("\\n\"\n\"");
        let mut po = format!("\"{joined}\"");
        let nl_count = escaped.matches('\n').count();
        if nl_count > 0 && (nl_count > 1 || !escaped.ends_with('\n')) {
            po = format!("\"\"\n{po}");
        }
        po.replace("\n\"\"", "")
    }

    /// Port of `PO::unpoify`.
    pub fn unpoify(input_string: &str) -> String {
        let mut unpoified = String::new();
        let mut prev_bs = false;
        for line in input_string.split('\n') {
            let trimmed = Self::trim_quotes(line.trim());
            for ch in trimmed.chars() {
                if !prev_bs {
                    if ch == '\\' {
                        prev_bs = true;
                    } else {
                        unpoified.push(ch);
                    }
                } else {
                    prev_bs = false;
                    match ch {
                        't' => unpoified.push('\t'),
                        'n' => unpoified.push('\n'),
                        'r' => unpoified.push('\r'),
                        '\\' => unpoified.push('\\'),
                        other => unpoified.push(other),
                    }
                }
            }
        }
        unpoified.replace("\r\n", "\n").replace('\r', "\n")
    }

    /// Port of `PO::prepend_each_line`.
    pub fn prepend_each_line(input_string: &str, with: &str) -> String {
        let mut lines: Vec<&str> = input_string.split('\n').collect();
        let mut append = "";
        if input_string.ends_with('\n') && lines.last() == Some(&"") {
            lines.pop();
            append = "\n";
        }
        let prefixed: Vec<String> = lines.into_iter().map(|l| format!("{with}{l}")).collect();
        format!("{}{append}", prefixed.join("\n"))
    }

    /// Port of `PO::comment_block`.
    pub fn comment_block(text: &str, ch: char) -> String {
        let wrapped = wordwrap(text, PO_MAX_LINE_LEN - 3);
        Self::prepend_each_line(&wrapped, &format!("#{ch} "))
    }

    /// Port of `PO::export_entry`.
    pub fn export_entry(entry: &TranslationEntry) -> Option<String> {
        let singular = entry.singular.as_deref()?;
        if singular.is_empty() {
            return None;
        }
        let mut po = Vec::new();
        if !entry.translator_comments.is_empty() {
            po.push(Self::comment_block(&entry.translator_comments, ' '));
        }
        if !entry.extracted_comments.is_empty() {
            po.push(Self::comment_block(&entry.extracted_comments, '.'));
        }
        if !entry.references.is_empty() {
            po.push(Self::comment_block(&entry.references.join(" "), ':'));
        }
        if !entry.flags.is_empty() {
            po.push(Self::comment_block(&entry.flags.join(", "), ','));
        }
        if let Some(ctx) = entry.context.as_deref()
            && !ctx.is_empty()
        {
            po.push(format!("msgctxt {}", Self::poify(ctx)));
        }
        po.push(format!("msgid {}", Self::poify(singular)));
        if !entry.is_plural {
            let tr = entry.translations.first().map(String::as_str).unwrap_or("");
            let tr = Self::match_begin_and_end_newlines(tr, singular);
            po.push(format!("msgstr {}", Self::poify(&tr)));
        } else {
            let plural = entry.plural.as_deref().unwrap_or("");
            po.push(format!("msgid_plural {}", Self::poify(plural)));
            let trs: Vec<&str> = if entry.translations.is_empty() {
                vec!["", ""]
            } else {
                entry.translations.iter().map(String::as_str).collect()
            };
            for (i, tr) in trs.iter().enumerate() {
                let tr = Self::match_begin_and_end_newlines(tr, plural);
                po.push(format!("msgstr[{i}] {}", Self::poify(&tr)));
            }
        }
        Some(po.join("\n"))
    }

    /// Port of `PO::match_begin_and_end_newlines`.
    pub fn match_begin_and_end_newlines(translation: &str, original: &str) -> String {
        if translation.is_empty() {
            return String::new();
        }
        let orig_begin = original.starts_with('\n');
        let orig_end = original.ends_with('\n');
        let mut res = translation.to_string();
        if orig_begin {
            if !res.starts_with('\n') {
                res.insert(0, '\n');
            }
        } else if res.starts_with('\n') {
            res = res.trim_start_matches('\n').to_string();
        }
        if orig_end {
            if !res.ends_with('\n') {
                res.push('\n');
            }
        } else if res.ends_with('\n') {
            res = res.trim_end_matches('\n').to_string();
        }
        res
    }

    /// Port of `PO::is_final`.
    pub fn is_final(context: &str) -> bool {
        context == "msgstr" || context == "msgstr_plural"
    }

    /// Port of `PO::trim_quotes`.
    pub fn trim_quotes(s: &str) -> &str {
        let s = s.strip_prefix('"').unwrap_or(s);
        s.strip_suffix('"').unwrap_or(s)
    }

    /// Port of `PO::add_comment_to_entry`.
    pub fn add_comment_to_entry(entry: &mut TranslationEntry, po_comment_line: &str) {
        let first_two = po_comment_line.get(0..2).unwrap_or("");
        let comment = po_comment_line.get(2..).unwrap_or("").trim();
        if first_two == "#:" {
            for r in comment.split_whitespace() {
                entry.references.push(r.to_string());
            }
        } else if first_two == "#." {
            entry.extracted_comments = format!("{}\n{comment}", entry.extracted_comments)
                .trim()
                .to_string();
        } else if first_two == "#," {
            for f in comment.split(',') {
                let f = f.trim();
                if !f.is_empty() {
                    entry.flags.push(f.to_string());
                }
            }
        } else {
            entry.translator_comments = format!("{}\n{comment}", entry.translator_comments)
                .trim()
                .to_string();
        }
    }

    /// Port of `PO::read_line`.
    pub fn read_line<R: BufRead>(&mut self, reader: &mut R, action: &str) -> Option<String> {
        if action == "clear" {
            self.last_line.clear();
            self.use_last_line = false;
            return Some(String::new());
        }
        if action == "put-back" {
            self.use_last_line = true;
            return Some(String::new());
        }
        let line = if self.use_last_line {
            self.last_line.clone()
        } else {
            let mut buf = String::new();
            let n = reader.read_line(&mut buf).ok()?;
            if n == 0 {
                return None;
            }
            if buf.ends_with("\r\n") {
                buf.truncate(buf.len() - 2);
                buf.push('\n');
            }
            buf
        };
        self.last_line = line.clone();
        self.use_last_line = false;
        Some(line)
    }

    /// Port of `PO::read_entry`.
    pub fn read_entry<R: BufRead>(
        &mut self,
        reader: &mut R,
        lineno: &mut usize,
    ) -> Result<Option<TranslationEntry>, ()> {
        let mut entry = TranslationEntry::default();
        let mut context = String::new();
        let mut msgstr_index: usize = 0;

        loop {
            *lineno += 1;
            let Some(line) = self.read_line(reader, "read") else {
                if Self::is_final(&context) {
                    break;
                } else if context.is_empty() {
                    return Ok(None);
                } else {
                    return Err(());
                }
            };
            if line == "\n" {
                continue;
            }
            let trimmed = line.trim();
            if trimmed.starts_with('#') {
                if Self::is_final(&context) {
                    self.read_line(reader, "put-back");
                    *lineno -= 1;
                    break;
                }
                if !context.is_empty() && context != "comment" {
                    return Err(());
                }
                Self::add_comment_to_entry(&mut entry, trimmed);
            } else if let Some(rest) = strip_po_keyword(trimmed, "msgctxt") {
                if Self::is_final(&context) {
                    self.read_line(reader, "put-back");
                    *lineno -= 1;
                    break;
                }
                if !context.is_empty() && context != "comment" {
                    return Err(());
                }
                context = "msgctxt".to_string();
                let s = Self::unpoify(rest);
                entry.context = Some(format!("{}{s}", entry.context.unwrap_or_default()));
            } else if let Some(rest) = strip_po_keyword(trimmed, "msgid") {
                if Self::is_final(&context) {
                    self.read_line(reader, "put-back");
                    *lineno -= 1;
                    break;
                }
                if !context.is_empty() && context != "msgctxt" && context != "comment" {
                    return Err(());
                }
                context = "msgid".to_string();
                let s = Self::unpoify(rest);
                entry.singular = Some(format!("{}{s}", entry.singular.unwrap_or_default()));
            } else if let Some(rest) = strip_po_keyword(trimmed, "msgid_plural") {
                if context != "msgid" {
                    return Err(());
                }
                context = "msgid_plural".to_string();
                entry.is_plural = true;
                let s = Self::unpoify(rest);
                entry.plural = Some(format!("{}{s}", entry.plural.unwrap_or_default()));
            } else if let Some(rest) = strip_po_keyword(trimmed, "msgstr") {
                if context != "msgid" {
                    return Err(());
                }
                context = "msgstr".to_string();
                entry.translations = vec![Self::unpoify(rest)];
            } else if let Some((idx, rest)) = parse_msgstr_plural(trimmed) {
                if context != "msgid_plural" && context != "msgstr_plural" {
                    return Err(());
                }
                context = "msgstr_plural".to_string();
                msgstr_index = idx;
                if entry.translations.len() <= idx {
                    entry.translations.resize(idx + 1, String::new());
                }
                entry.translations[idx] = Self::unpoify(rest);
            } else if trimmed.starts_with('"') && trimmed.ends_with('"') {
                let unp = Self::unpoify(trimmed);
                match context.as_str() {
                    "msgid" => {
                        entry.singular =
                            Some(format!("{}{unp}", entry.singular.unwrap_or_default()))
                    }
                    "msgctxt" => {
                        entry.context = Some(format!("{}{unp}", entry.context.unwrap_or_default()))
                    }
                    "msgid_plural" => {
                        entry.plural = Some(format!("{}{unp}", entry.plural.unwrap_or_default()))
                    }
                    "msgstr" => {
                        if entry.translations.is_empty() {
                            entry.translations.push(String::new());
                        }
                        entry.translations[0].push_str(&unp);
                    }
                    "msgstr_plural" => {
                        if entry.translations.len() <= msgstr_index {
                            entry.translations.resize(msgstr_index + 1, String::new());
                        }
                        entry.translations[msgstr_index].push_str(&unp);
                    }
                    _ => return Err(()),
                }
            } else {
                return Err(());
            }
        }

        let have_tr = entry.translations.iter().any(|t| !t.is_empty());
        if !have_tr {
            entry.translations.clear();
        }
        Ok(Some(entry))
    }

    /// Port of `PO::import_from_file`.
    pub fn import_from_file(&mut self, filename: &str) -> bool {
        let Ok(f) = File::open(filename) else {
            return false;
        };
        let mut reader = BufReader::new(f);
        let mut lineno = 0usize;
        let mut had_err = false;
        loop {
            match self.read_entry(&mut reader, &mut lineno) {
                Ok(Some(entry)) => {
                    if entry.singular.as_deref() == Some("") {
                        let raw = entry.translations.first().map(String::as_str).unwrap_or("");
                        let headers = GettextTranslations::make_headers(raw);
                        self.set_headers(&headers);
                    } else {
                        self.add_entry(entry);
                    }
                }
                Ok(None) => break,
                Err(()) => {
                    had_err = true;
                    break;
                }
            }
        }
        self.read_line(&mut reader, "clear");
        if had_err {
            return false;
        }
        !self.gettext.base.headers.is_empty() || !self.gettext.base.entries.is_empty()
    }
}

fn strip_po_keyword<'a>(line: &'a str, kw: &str) -> Option<&'a str> {
    let rest = line.strip_prefix(kw)?;
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let rest = rest.trim_start();
    if rest.starts_with('"') && rest.ends_with('"') {
        Some(rest)
    } else {
        None
    }
}

fn parse_msgstr_plural(line: &str) -> Option<(usize, &str)> {
    let rest = line.strip_prefix("msgstr[")?;
    let (idx_str, rest) = rest.split_once(']')?;
    let idx: usize = idx_str.parse().ok()?;
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let rest = rest.trim_start();
    if rest.starts_with('"') && rest.ends_with('"') {
        Some((idx, rest))
    } else {
        None
    }
}

fn wordwrap(text: &str, width: usize) -> String {
    let mut out_lines = Vec::new();
    for line in text.split('\n') {
        if line.len() <= width {
            out_lines.push(line.to_string());
            continue;
        }
        let mut current = String::new();
        for word in line.split(' ') {
            if current.is_empty() {
                current.push_str(word);
            } else if current.len() + 1 + word.len() <= width {
                current.push(' ');
                current.push_str(word);
            } else {
                out_lines.push(current);
                current = word.to_string();
            }
        }
        out_lines.push(current);
    }
    out_lines.join("\n")
}

// ---------------------------------------------------------------------------
// wp-includes/pomo/mo.php — MO
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct Mo {
    pub gettext: GettextTranslations,
    filename: String,
}

impl Mo {
    pub fn new() -> Self {
        Self {
            gettext: GettextTranslations::new(),
            filename: String::new(),
        }
    }

    /// Port of `MO::get_filename`.
    pub fn get_filename(&self) -> &str {
        &self.filename
    }

    /// Port of `MO::import_from_file`.
    pub fn import_from_file(&mut self, filename: &str) -> bool {
        let mut reader = PomoFileReader::new(filename);
        if !reader.is_resource() {
            return false;
        }
        self.filename = filename.to_string();
        self.import_from_reader(&mut reader)
    }

    /// Port of `MO::export_to_file`.
    pub fn export_to_file(&self, filename: &str) -> bool {
        let Ok(mut fh) = File::create(filename) else {
            return false;
        };
        self.export_to_file_handle(&mut fh)
    }

    /// Port of `MO::export`.
    pub fn export(&self) -> Option<Vec<u8>> {
        let mut buf = Vec::new();
        if self.export_to_file_handle(&mut buf) {
            Some(buf)
        } else {
            None
        }
    }

    /// Port of `MO::is_entry_good_for_export`.
    pub fn is_entry_good_for_export(entry: &TranslationEntry) -> bool {
        if entry.translations.is_empty() {
            return false;
        }
        entry.translations.iter().any(|t| !t.is_empty() && t != "0")
    }

    /// Port of `MO::export_to_file_handle`.
    pub fn export_to_file_handle<W: Write>(&self, writer: &mut W) -> bool {
        let entries: Vec<&TranslationEntry> = self
            .gettext
            .base
            .entries
            .values()
            .filter(|e| Self::is_entry_good_for_export(e))
            .collect();
        let magic: u32 = 0x950412de;
        let revision: u32 = 0;
        let total: u32 = (entries.len() + 1) as u32;
        let originals_lengths_addr: u32 = 28;
        let translations_lengths_addr: u32 = originals_lengths_addr + 8 * total;
        let size_of_hash: u32 = 0;
        let hash_addr: u32 = translations_lengths_addr + 8 * total;
        let mut current_addr: u32 = hash_addr;

        for word in [
            magic,
            revision,
            total,
            originals_lengths_addr,
            translations_lengths_addr,
            size_of_hash,
            hash_addr,
        ] {
            if writer.write_all(&word.to_le_bytes()).is_err() {
                return false;
            }
        }

        // Headers' msgid is empty string.
        if writer.write_all(&0u32.to_le_bytes()).is_err()
            || writer.write_all(&current_addr.to_le_bytes()).is_err()
        {
            return false;
        }
        current_addr += 1;
        let mut originals_table: Vec<u8> = vec![0];

        for entry in &entries {
            let orig = Self::export_original(entry);
            let len = orig.len() as u32;
            originals_table.extend_from_slice(&orig);
            originals_table.push(0);
            if writer.write_all(&len.to_le_bytes()).is_err()
                || writer.write_all(&current_addr.to_le_bytes()).is_err()
            {
                return false;
            }
            current_addr += len + 1;
        }

        let exported_headers = self.export_headers();
        let hdr_bytes = exported_headers.as_bytes();
        let hdr_len = hdr_bytes.len() as u32;
        if writer.write_all(&hdr_len.to_le_bytes()).is_err()
            || writer.write_all(&current_addr.to_le_bytes()).is_err()
        {
            return false;
        }
        current_addr += hdr_len + 1;
        let mut translations_table: Vec<u8> = Vec::new();
        translations_table.extend_from_slice(hdr_bytes);
        translations_table.push(0);

        for entry in &entries {
            let tr = Self::export_translations(entry);
            let len = tr.len() as u32;
            translations_table.extend_from_slice(&tr);
            translations_table.push(0);
            if writer.write_all(&len.to_le_bytes()).is_err()
                || writer.write_all(&current_addr.to_le_bytes()).is_err()
            {
                return false;
            }
            current_addr += len + 1;
        }

        writer.write_all(&originals_table).is_ok() && writer.write_all(&translations_table).is_ok()
    }

    /// Port of `MO::export_original`.
    pub fn export_original(entry: &TranslationEntry) -> Vec<u8> {
        let mut out = Vec::new();
        if let Some(ctx) = entry.context.as_deref()
            && !ctx.is_empty()
        {
            out.extend_from_slice(ctx.as_bytes());
            out.push(0x04);
        }
        if let Some(s) = entry.singular.as_deref() {
            out.extend_from_slice(s.as_bytes());
        }
        if entry.is_plural {
            out.push(0x00);
            if let Some(p) = entry.plural.as_deref() {
                out.extend_from_slice(p.as_bytes());
            }
        }
        out
    }

    /// Port of `MO::export_translations`.
    pub fn export_translations(entry: &TranslationEntry) -> Vec<u8> {
        if entry.is_plural {
            entry.translations.join("\0").into_bytes()
        } else {
            entry
                .translations
                .first()
                .map(|s| s.as_bytes().to_vec())
                .unwrap_or_default()
        }
    }

    /// Port of `MO::export_headers`.
    pub fn export_headers(&self) -> String {
        let mut out = String::new();
        for (h, v) in &self.gettext.base.headers {
            out.push_str(&format!("{h}: {v}\n"));
        }
        out
    }

    /// Port of `MO::get_byteorder`.
    pub fn get_byteorder(magic: u32) -> Option<&'static str> {
        match magic {
            0x950412de => Some("little"),
            0xde120495 => Some("big"),
            _ => None,
        }
    }

    /// Port of `MO::import_from_reader`.
    pub fn import_from_reader(&mut self, reader: &mut PomoFileReader) -> bool {
        let Some(magic) = reader.readint32() else {
            return false;
        };
        let Some(endian_str) = Self::get_byteorder(magic) else {
            return false;
        };
        reader.set_endian(endian_str);
        let Some(hdr_ints) = reader.readint32array(6) else {
            return false;
        };
        let revision = hdr_ints[0];
        let total = hdr_ints[1] as usize;
        let orig_addr = hdr_ints[2] as usize;
        let trans_addr = hdr_ints[3] as usize;
        let hash_len = hdr_ints[4] as usize;
        let hash_addr = hdr_ints[5] as usize;

        if revision != 0 {
            return false;
        }
        if !reader.seekto(orig_addr) {
            return false;
        }
        let orig_len = trans_addr.saturating_sub(orig_addr);
        if orig_len != total * 8 {
            return false;
        }
        let Some(orig_raw) = reader.read(orig_len) else {
            return false;
        };
        if orig_raw.len() != orig_len {
            return false;
        }
        let trans_len = hash_addr.saturating_sub(trans_addr);
        if trans_len != total * 8 {
            return false;
        }
        let Some(trans_raw) = reader.read(trans_len) else {
            return false;
        };
        if trans_raw.len() != trans_len {
            return false;
        }
        let strings_addr = hash_addr + hash_len * 4;
        if !reader.seekto(strings_addr) {
            return false;
        }
        let strings = reader.read_all();
        reader.close();

        let is_big = endian_str == "big";
        let read_u32 = |b: &[u8]| -> u32 {
            let arr: [u8; 4] = b.try_into().unwrap();
            if is_big {
                u32::from_be_bytes(arr)
            } else {
                u32::from_le_bytes(arr)
            }
        };

        for i in 0..total {
            let o_len = read_u32(&orig_raw[i * 8..i * 8 + 4]) as usize;
            let o_pos =
                (read_u32(&orig_raw[i * 8 + 4..i * 8 + 8]) as usize).saturating_sub(strings_addr);
            let t_len = read_u32(&trans_raw[i * 8..i * 8 + 4]) as usize;
            let t_pos =
                (read_u32(&trans_raw[i * 8 + 4..i * 8 + 8]) as usize).saturating_sub(strings_addr);

            let orig_bytes = reader.base.substr(&strings, o_pos, o_len);
            let trans_bytes = reader.base.substr(&strings, t_pos, t_len);
            let orig_str = String::from_utf8_lossy(&orig_bytes);
            let trans_str = String::from_utf8_lossy(&trans_bytes);

            if orig_str.is_empty() {
                let hdrs = GettextTranslations::make_headers(&trans_str);
                self.gettext.set_headers(&hdrs);
            } else {
                let entry = Self::make_entry(&orig_str, &trans_str);
                self.gettext.base.add_entry(entry);
            }
        }
        true
    }

    /// Port of `MO::make_entry`.
    pub fn make_entry(original: &str, translation: &str) -> TranslationEntry {
        let mut entry = TranslationEntry::default();
        let rest = if let Some((ctx, r)) = original.split_once('\x04') {
            entry.context = Some(ctx.to_string());
            r
        } else {
            original
        };
        if let Some((sing, plur)) = rest.split_once('\0') {
            entry.singular = Some(sing.to_string());
            entry.is_plural = true;
            entry.plural = Some(plur.to_string());
        } else {
            entry.singular = Some(rest.to_string());
        }
        entry.translations = translation.split('\0').map(String::from).collect();
        entry
    }

    /// Port of `MO::select_plural_form`.
    pub fn select_plural_form(&mut self, count: i64) -> usize {
        self.gettext.gettext_select_plural_form(count)
    }

    /// Port of `MO::get_plural_forms_count`.
    pub fn get_plural_forms_count(&self) -> usize {
        self.gettext._nplurals
    }
}
