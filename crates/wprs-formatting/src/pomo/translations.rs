//! Port of `wp-includes/pomo/translations.php` (`Translations`, `Gettext_Translations`, `NOOP_Translations`).

use super::entry::{TranslationEntry, TranslationEntryArgs};
use super::plural_forms::PluralForms;

/// Base translations container (`Translations`).
#[derive(Debug, Clone, Default)]
pub struct Translations {
    pub entries: Vec<(String, TranslationEntry)>,
    pub headers: Vec<(String, String)>,
}

impl Translations {
    pub fn new() -> Self {
        Self::default()
    }

    /// `Translations::add_entry( $entry )`.
    pub fn add_entry(&mut self, entry: TranslationEntry) -> bool {
        let Some(key) = entry.key() else {
            return false;
        };
        if let Some(slot) = self.entries.iter_mut().find(|(k, _)| *k == key) {
            slot.1 = entry;
        } else {
            self.entries.push((key, entry));
        }
        true
    }

    /// `Translations::add_entry_or_merge( $entry )`.
    pub fn add_entry_or_merge(&mut self, entry: TranslationEntry) -> bool {
        let Some(key) = entry.key() else {
            return false;
        };
        if let Some(slot) = self.entries.iter_mut().find(|(k, _)| *k == key) {
            slot.1.merge_with(&entry);
        } else {
            self.entries.push((key, entry));
        }
        true
    }

    /// `Translations::set_header( $header, $value )`.
    pub fn set_header(&mut self, header: &str, value: &str) {
        if let Some(slot) = self.headers.iter_mut().find(|(k, _)| k == header) {
            slot.1 = value.to_string();
        } else {
            self.headers.push((header.to_string(), value.to_string()));
        }
    }

    /// `Translations::set_headers( $headers )`.
    pub fn set_headers(&mut self, headers: &[(String, String)]) {
        for (h, v) in headers {
            self.set_header(h, v);
        }
    }

    /// `Translations::get_header( $header )`.
    pub fn get_header(&self, header: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k == header)
            .map(|(_, v)| v.as_str())
    }

    /// `Translations::translate_entry( &$entry )`.
    pub fn translate_entry(&self, entry: &TranslationEntry) -> Option<&TranslationEntry> {
        let key = entry.key()?;
        self.entries.iter().find(|(k, _)| *k == key).map(|(_, e)| e)
    }

    /// `Translations::translate( $singular, $context = null )`.
    pub fn translate(&self, singular: &str, context: Option<&str>) -> String {
        let probe = TranslationEntry::new(TranslationEntryArgs {
            singular: Some(singular.to_string()),
            context: context.map(ToString::to_string),
            ..Default::default()
        });
        if let Some(found) = self.translate_entry(&probe)
            && let Some(first) = found.translations.first()
        {
            return first.clone();
        }
        singular.to_string()
    }

    /// `Translations::select_plural_form( $count )`.
    pub fn select_plural_form(&self, count: i64) -> i64 {
        if count == 1 { 0 } else { 1 }
    }

    /// `Translations::get_plural_forms_count()`.
    pub fn get_plural_forms_count(&self) -> i64 {
        2
    }

    /// `Translations::translate_plural( $singular, $plural, $count, $context = null )`.
    pub fn translate_plural(
        &self,
        singular: &str,
        plural: &str,
        count: i64,
        context: Option<&str>,
    ) -> String {
        let index = self.select_plural_form(count);
        let total = self.get_plural_forms_count();
        self.translate_plural_with(singular, plural, count, context, index, total)
    }

    pub(crate) fn translate_plural_with(
        &self,
        singular: &str,
        plural: &str,
        count: i64,
        context: Option<&str>,
        index: i64,
        total_plural_forms: i64,
    ) -> String {
        let probe = TranslationEntry::new(TranslationEntryArgs {
            singular: Some(singular.to_string()),
            plural: Some(plural.to_string()),
            context: context.map(ToString::to_string),
            ..Default::default()
        });
        if let Some(translated) = self.translate_entry(&probe)
            && index >= 0
            && index < total_plural_forms
            && let Some(chosen) = translated.translations.get(index as usize)
        {
            return chosen.clone();
        }
        if count == 1 {
            singular.to_string()
        } else {
            plural.to_string()
        }
    }

    /// `Translations::merge_with( &$other )`.
    pub fn merge_with(&mut self, other: &Self) {
        for (_, entry) in &other.entries {
            self.add_entry(entry.clone());
        }
    }

    /// `Translations::merge_originals_with( &$other )`.
    pub fn merge_originals_with(&mut self, other: &Self) {
        for (_, entry) in &other.entries {
            self.add_entry_or_merge(entry.clone());
        }
    }
}

/// Gettext-aware translations container (`Gettext_Translations`).
#[derive(Debug, Clone, Default)]
pub struct GettextTranslations {
    pub base: Translations,
    pub nplurals: Option<i64>,
    pub plural_handler: Option<PluralForms>,
}

impl GettextTranslations {
    pub fn new() -> Self {
        Self::default()
    }

    /// `Gettext_Translations::nplurals_and_expression_from_header( $header )`.
    pub fn nplurals_and_expression_from_header(&self, header: Option<&str>) -> (i64, String) {
        let Some(h) = header else {
            return (2, "n != 1".to_string());
        };
        if let Some(parsed) = parse_plural_forms_header(h) {
            parsed
        } else {
            (2, "n != 1".to_string())
        }
    }

    /// `Gettext_Translations::make_plural_form_function( $nplurals, $expression )`.
    pub fn make_plural_form_function(&self, _nplurals: i64, expression: &str) -> PluralForms {
        let trimmed = expression.trim_end_matches(';');
        PluralForms::new(trimmed)
            .unwrap_or_else(|_| PluralForms::new("n != 1").expect("default plural expr is valid"))
    }

    /// `Gettext_Translations::gettext_select_plural_form( $count )`.
    pub fn gettext_select_plural_form(&mut self, count: i64) -> i64 {
        if self.plural_handler.is_none() {
            let header = self
                .base
                .get_header("Plural-Forms")
                .map(ToString::to_string);
            let (nplurals, expr) = self.nplurals_and_expression_from_header(header.as_deref());
            self.nplurals = Some(nplurals);
            self.plural_handler = Some(self.make_plural_form_function(nplurals, &expr));
        }
        self.plural_handler
            .as_mut()
            .unwrap()
            .get(count)
            .unwrap_or(0)
    }

    /// `Gettext_Translations::parenthesize_plural_exression( $expression )`.
    pub fn parenthesize_plural_exression(&self, expression: &str) -> String {
        let full = format!("{expression};");
        let mut res = String::with_capacity(full.len() + 16);
        let mut depth = 0usize;
        for b in full.bytes() {
            match b {
                b'?' => {
                    res.push_str(" ? (");
                    depth += 1;
                }
                b':' => {
                    res.push_str(") : (");
                }
                b';' => {
                    for _ in 0..depth {
                        res.push(')');
                    }
                    res.push(';');
                    depth = 0;
                }
                other => res.push(other as char),
            }
        }
        res.trim_end_matches(';').to_string()
    }

    /// `Gettext_Translations::make_headers( $translation )`.
    pub fn make_headers(&self, translation: &str) -> Vec<(String, String)> {
        let normalized = translation.replace("\\n", "\n");
        let mut headers: Vec<(String, String)> = Vec::new();
        for line in normalized.split('\n') {
            let Some((k, v)) = line.split_once(':') else {
                continue;
            };
            let k = php_trim(k).to_string();
            let v = php_trim(v).to_string();
            if let Some(slot) = headers.iter_mut().find(|(ek, _)| *ek == k) {
                slot.1 = v;
            } else {
                headers.push((k, v));
            }
        }
        headers
    }

    /// `Gettext_Translations::set_header( $header, $value )`.
    pub fn set_header(&mut self, header: &str, value: &str) {
        self.base.set_header(header, value);
        if header == "Plural-Forms" {
            let val = self
                .base
                .get_header("Plural-Forms")
                .map(ToString::to_string);
            let (nplurals, expr) = self.nplurals_and_expression_from_header(val.as_deref());
            self.nplurals = Some(nplurals);
            self.plural_handler = Some(self.make_plural_form_function(nplurals, &expr));
        }
    }

    /// `Gettext_Translations::set_headers( $headers )`.
    pub fn set_headers(&mut self, headers: &[(String, String)]) {
        for (h, v) in headers {
            self.set_header(h, v);
        }
    }
}

/// Exact port of `/^\s*nplurals\s*=\s*(\d+)\s*;\s+plural\s*=\s*(.+)$/`.
fn parse_plural_forms_header(header: &str) -> Option<(i64, String)> {
    // PHP's `.` does not match `\n`, `$` matches end of string (or before trailing `\n`).
    let line = header.strip_suffix('\n').unwrap_or(header);
    if line.contains('\n') {
        return None;
    }
    let s = line.trim_start_matches(|c: char| c.is_ascii_whitespace());
    let s = s.strip_prefix("nplurals")?;
    let s = s.trim_start_matches(|c: char| c.is_ascii_whitespace());
    let s = s.strip_prefix('=')?;
    let s = s.trim_start_matches(|c: char| c.is_ascii_whitespace());
    let digit_end = s.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digit_end == 0 {
        return None;
    }
    let nplurals: i64 = s[..digit_end].parse().ok()?;
    let s = &s[digit_end..];
    let s = s.trim_start_matches(|c: char| c.is_ascii_whitespace());
    let s = s.strip_prefix(';')?;
    let ws_count = s.bytes().take_while(|b| b.is_ascii_whitespace()).count();
    if ws_count == 0 {
        return None;
    }
    let s = &s[ws_count..];
    let s = s.strip_prefix("plural")?;
    let s = s.trim_start_matches(|c: char| c.is_ascii_whitespace());
    let s = s.strip_prefix('=')?;
    let s = s.trim_start_matches(|c: char| c.is_ascii_whitespace());
    if s.is_empty() {
        return None;
    }
    Some((nplurals, php_trim(s).to_string()))
}

pub(crate) fn php_trim(s: &str) -> &str {
    s.trim_matches([' ', '\t', '\n', '\r', '\0', '\x0B'])
}

/// No-op translations container (`NOOP_Translations`).
#[derive(Debug, Clone, Default)]
pub struct NoopTranslations {
    pub entries: Vec<(String, TranslationEntry)>,
    pub headers: Vec<(String, String)>,
}

impl NoopTranslations {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_entry(&mut self, _entry: TranslationEntry) -> bool {
        true
    }

    pub fn set_header(&mut self, _header: &str, _value: &str) {}

    pub fn set_headers(&mut self, _headers: &[(String, String)]) {}

    pub fn get_header(&self, _header: &str) -> Option<&str> {
        None
    }

    pub fn translate_entry(&self, _entry: &TranslationEntry) -> Option<&TranslationEntry> {
        None
    }

    pub fn translate(&self, singular: &str, _context: Option<&str>) -> String {
        singular.to_string()
    }

    pub fn select_plural_form(&self, count: i64) -> i64 {
        if count == 1 { 0 } else { 1 }
    }

    pub fn get_plural_forms_count(&self) -> i64 {
        2
    }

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

    pub fn merge_with(&mut self, _other: &Translations) {}
}
