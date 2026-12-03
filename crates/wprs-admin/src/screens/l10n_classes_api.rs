//! Port of WordPress i18n/l10n core classes:
//! - `wp-includes/class-wp-locale.php` (`WP_Locale`)
//! - `wp-includes/class-wp-locale-switcher.php` (`WP_Locale_Switcher`)
//! - `wp-includes/class-wp-textdomain-registry.php` (`WP_Textdomain_Registry`)
//! - `wp-includes/l10n/class-wp-translation-file.php` (`WP_Translation_File`)
//! - `wp-includes/l10n/class-wp-translation-file-mo.php` (`WP_Translation_File_MO`)
//! - `wp-includes/l10n/class-wp-translation-file-php.php` (`WP_Translation_File_PHP`)
//! - `wp-includes/l10n/class-wp-translation-controller.php` (`WP_Translation_Controller`)
//! - `wp-includes/l10n/class-wp-translations.php` (`WP_Translations`)

use std::collections::BTreeMap;
use std::path::Path;
use wprs_hooks::{HookContext, apply_filters, do_action};
use wprs_php::Value;

// ---------------------------------------------------------------------------
// WP_Locale (wp-includes/class-wp-locale.php)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct WpLocale {
    pub weekday: BTreeMap<usize, String>,
    pub weekday_initial: BTreeMap<String, String>,
    pub weekday_abbrev: BTreeMap<String, String>,
    pub month: BTreeMap<String, String>,
    pub month_genitive: BTreeMap<String, String>,
    pub month_abbrev: BTreeMap<String, String>,
    pub meridiem: BTreeMap<String, String>,
    pub text_direction: String,
    pub number_format: BTreeMap<String, String>,
    pub list_item_separator: String,
    pub word_count_type: String,
}

impl Default for WpLocale {
    fn default() -> Self {
        Self::new()
    }
}

impl WpLocale {
    pub fn new() -> Self {
        let mut loc = Self {
            weekday: BTreeMap::new(),
            weekday_initial: BTreeMap::new(),
            weekday_abbrev: BTreeMap::new(),
            month: BTreeMap::new(),
            month_genitive: BTreeMap::new(),
            month_abbrev: BTreeMap::new(),
            meridiem: BTreeMap::new(),
            text_direction: "ltr".to_string(),
            number_format: BTreeMap::new(),
            list_item_separator: ", ".to_string(),
            word_count_type: "words".to_string(),
        };
        loc.init();
        let _ = loc.register_globals();
        loc
    }

    pub fn init(&mut self) {
        let days = [
            (0, "Sunday", "S", "Sun"),
            (1, "Monday", "M", "Mon"),
            (2, "Tuesday", "T", "Tue"),
            (3, "Wednesday", "W", "Wed"),
            (4, "Thursday", "T", "Thu"),
            (5, "Friday", "F", "Fri"),
            (6, "Saturday", "S", "Sat"),
        ];
        for (idx, full, init, abbr) in days {
            self.weekday.insert(idx, full.to_string());
            self.weekday_initial
                .insert(full.to_string(), init.to_string());
            self.weekday_abbrev
                .insert(full.to_string(), abbr.to_string());
        }

        let months = [
            ("01", "January", "Jan"),
            ("02", "February", "Feb"),
            ("03", "March", "Mar"),
            ("04", "April", "Apr"),
            ("05", "May", "May"),
            ("06", "June", "Jun"),
            ("07", "July", "Jul"),
            ("08", "August", "Aug"),
            ("09", "September", "Sep"),
            ("10", "October", "Oct"),
            ("11", "November", "Nov"),
            ("12", "December", "Dec"),
        ];
        for (num, full, abbr) in months {
            self.month.insert(num.to_string(), full.to_string());
            self.month_genitive
                .insert(num.to_string(), full.to_string());
            self.month_abbrev.insert(full.to_string(), abbr.to_string());
        }

        for m in ["am", "pm", "AM", "PM"] {
            self.meridiem.insert(m.to_string(), m.to_string());
        }

        self.number_format
            .insert("thousands_sep".to_string(), ",".to_string());
        self.number_format
            .insert("decimal_point".to_string(), ".".to_string());
        self.list_item_separator = ", ".to_string();
        self.text_direction = "ltr".to_string();
        self.word_count_type = self.get_word_count_type();
    }

    pub fn get_weekday(&self, weekday_number: usize) -> &str {
        self.weekday
            .get(&weekday_number)
            .map(String::as_str)
            .unwrap_or("")
    }

    pub fn get_weekday_initial(&self, weekday_name: &str) -> &str {
        self.weekday_initial
            .get(weekday_name)
            .map(String::as_str)
            .unwrap_or("")
    }

    pub fn get_weekday_abbrev(&self, weekday_name: &str) -> &str {
        self.weekday_abbrev
            .get(weekday_name)
            .map(String::as_str)
            .unwrap_or("")
    }

    pub fn get_month(&self, month_number: u32) -> &str {
        let key = format!("{month_number:02}");
        self.month.get(&key).map(String::as_str).unwrap_or("")
    }

    pub fn get_month_abbrev(&self, month_name: &str) -> &str {
        self.month_abbrev
            .get(month_name)
            .map(String::as_str)
            .unwrap_or("")
    }

    pub fn get_month_genitive(&self, month_number: u32) -> &str {
        let key = format!("{month_number:02}");
        self.month_genitive
            .get(&key)
            .map(String::as_str)
            .unwrap_or("")
    }

    pub fn get_meridiem(&self, meridiem: &str) -> &str {
        self.meridiem
            .get(meridiem)
            .map(String::as_str)
            .unwrap_or("")
    }

    pub fn register_globals(&self) -> Vec<&'static str> {
        vec![
            "weekday",
            "weekday_initial",
            "weekday_abbrev",
            "month",
            "month_abbrev",
        ]
    }

    pub fn is_rtl(&self) -> bool {
        self.text_direction == "rtl"
    }

    pub fn _strings_for_pot(&self) -> [&'static str; 3] {
        ["F j, Y", "g:i a", "F j, Y g:i a"]
    }

    pub fn get_list_item_separator(&self) -> &str {
        &self.list_item_separator
    }

    pub fn get_word_count_type(&self) -> String {
        let t = self.word_count_type.as_str();
        if t == "characters_excluding_spaces" || t == "characters_including_spaces" {
            t.to_string()
        } else {
            "words".to_string()
        }
    }
}

// ---------------------------------------------------------------------------
// WP_Locale_Switcher (wp-includes/class-wp-locale-switcher.php)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct WpLocaleSwitcher {
    stack: Vec<(String, Option<i64>)>,
    original_locale: String,
    available_languages: Vec<String>,
    pub initialized: bool,
    pub loaded_locales: Vec<String>,
}

impl WpLocaleSwitcher {
    pub fn new(original_locale: &str, mut available_languages: Vec<String>) -> Self {
        if !available_languages.iter().any(|l| l == "en_US") {
            available_languages.insert(0, "en_US".to_string());
        }
        Self {
            stack: Vec::new(),
            original_locale: original_locale.to_string(),
            available_languages,
            initialized: false,
            loaded_locales: Vec::new(),
        }
    }

    pub fn init(&mut self) {
        self.initialized = true;
    }

    pub fn switch_to_locale<C: HookContext>(
        &mut self,
        ctx: &mut C,
        locale: &str,
        user_id: Option<i64>,
    ) -> bool {
        let current = self
            .get_switched_locale()
            .unwrap_or(&self.original_locale)
            .to_string();
        if current == locale {
            return false;
        }
        if !self.available_languages.iter().any(|l| l == locale) {
            return false;
        }
        self.stack.push((locale.to_string(), user_id));
        self.change_locale(ctx, locale);
        let uid_val = match user_id {
            Some(id) => Value::Int(id),
            None => Value::Bool(false),
        };
        do_action(
            ctx,
            "switch_locale",
            &[Value::String(locale.as_bytes().to_vec()), uid_val],
        );
        true
    }

    pub fn switch_to_user_locale<C: HookContext>(
        &mut self,
        ctx: &mut C,
        user_id: i64,
        user_locale: &str,
    ) -> bool {
        self.switch_to_locale(ctx, user_locale, Some(user_id))
    }

    pub fn restore_previous_locale<C: HookContext>(&mut self, ctx: &mut C) -> Option<String> {
        let previous = self.stack.pop()?;
        let locale = self
            .stack
            .last()
            .map(|(l, _)| l.clone())
            .unwrap_or_else(|| self.original_locale.clone());
        self.change_locale(ctx, &locale);
        do_action(
            ctx,
            "restore_previous_locale",
            &[
                Value::String(locale.as_bytes().to_vec()),
                Value::String(previous.0.as_bytes().to_vec()),
            ],
        );
        Some(locale)
    }

    pub fn restore_current_locale<C: HookContext>(&mut self, ctx: &mut C) -> Option<String> {
        if self.stack.is_empty() {
            return None;
        }
        self.stack = vec![(self.original_locale.clone(), None)];
        self.restore_previous_locale(ctx)
    }

    pub fn is_switched(&self) -> bool {
        !self.stack.is_empty()
    }

    pub fn get_switched_locale(&self) -> Option<&str> {
        self.stack.last().map(|(l, _)| l.as_str())
    }

    pub fn get_switched_user_id(&self) -> Option<i64> {
        self.stack.last().and_then(|(_, uid)| *uid)
    }

    pub fn filter_locale(&self, locale: &str) -> String {
        if let Some(sw) = self.get_switched_locale() {
            sw.to_string()
        } else {
            locale.to_string()
        }
    }

    pub fn load_translations(&mut self, locale: &str) {
        self.loaded_locales.push(locale.to_string());
    }

    pub fn change_locale<C: HookContext>(&mut self, ctx: &mut C, locale: &str) {
        self.load_translations(locale);
        do_action(
            ctx,
            "change_locale",
            &[Value::String(locale.as_bytes().to_vec())],
        );
    }
}

// ---------------------------------------------------------------------------
// WP_Textdomain_Registry (wp-includes/class-wp-textdomain-registry.php)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct WpTextdomainRegistry {
    all: BTreeMap<String, BTreeMap<String, Option<String>>>,
    current: BTreeMap<String, Option<String>>,
    custom_paths: BTreeMap<String, String>,
    domains_with_translations: Vec<String>,
    wp_lang_dir: String,
    cache: BTreeMap<String, Vec<String>>,
    pub initialized: bool,
}

impl WpTextdomainRegistry {
    pub fn new(wp_lang_dir: &str) -> Self {
        Self {
            all: BTreeMap::new(),
            current: BTreeMap::new(),
            custom_paths: BTreeMap::new(),
            domains_with_translations: Vec::new(),
            wp_lang_dir: wp_lang_dir.trim_end_matches('/').to_string(),
            cache: BTreeMap::new(),
            initialized: false,
        }
    }

    pub fn init(&mut self) {
        self.initialized = true;
    }

    pub fn get<C: HookContext>(
        &mut self,
        ctx: &mut C,
        domain: &str,
        locale: &str,
    ) -> Option<String> {
        let path = if let Some(locales) = self.all.get(domain) {
            if let Some(p) = locales.get(locale) {
                p.clone()
            } else {
                self.get_path_from_lang_dir(ctx, domain, locale)
            }
        } else {
            self.get_path_from_lang_dir(ctx, domain, locale)
        };

        let val = match &path {
            Some(p) => Value::String(p.as_bytes().to_vec()),
            None => Value::Bool(false),
        };
        let filtered = apply_filters(
            ctx,
            "lang_dir_for_domain",
            val,
            &[
                Value::String(domain.as_bytes().to_vec()),
                Value::String(locale.as_bytes().to_vec()),
            ],
        );
        match filtered {
            Value::String(b) => Some(String::from_utf8_lossy(&b).into_owned()),
            _ => None,
        }
    }

    pub fn has(&self, domain: &str) -> bool {
        if let Some(Some(_)) = self.current.get(domain) {
            return true;
        }
        let all_empty = self.all.get(domain).is_none_or(|m| m.is_empty());
        if all_empty {
            return true;
        }
        self.domains_with_translations.iter().any(|d| d == domain)
    }

    pub fn set(&mut self, domain: &str, locale: &str, path: Option<&str>) {
        let normalized = path.and_then(|p| {
            if p.is_empty() {
                None
            } else {
                Some(format!("{}/", p.trim_end_matches('/')))
            }
        });
        self.all
            .entry(domain.to_string())
            .or_default()
            .insert(locale.to_string(), normalized.clone());
        self.current.insert(domain.to_string(), normalized);
    }

    pub fn set_custom_path(&mut self, domain: &str, path: &str) {
        if let Some(m) = self.all.get_mut(domain) {
            m.retain(|_, v| v.is_some());
        }
        if matches!(self.current.get(domain), Some(None)) {
            self.current.remove(domain);
        }
        self.custom_paths
            .insert(domain.to_string(), path.trim_end_matches('/').to_string());
    }

    pub fn get_language_files_from_path<C: HookContext>(
        &mut self,
        ctx: &mut C,
        path: &str,
    ) -> Vec<String> {
        let norm = format!("{}/", path.trim_end_matches('/'));
        let pre = apply_filters(
            ctx,
            "pre_get_language_files_from_path",
            Value::Null,
            &[Value::String(norm.as_bytes().to_vec())],
        );
        if let Value::Array(arr) = pre {
            return arr
                .iter()
                .filter_map(|(_, v)| match v {
                    Value::String(b) => Some(String::from_utf8_lossy(b).into_owned()),
                    _ => None,
                })
                .collect();
        }

        let cache_key = wprs_php::functions::md5_hex(norm.as_bytes());
        if let Some(cached) = self.cache.get(&cache_key) {
            return cached.clone();
        }

        let mut files = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&norm) {
            for entry in rd.flatten() {
                let p = entry.path();
                if let Some(s) = p.to_str()
                    && (s.ends_with(".mo") || s.ends_with(".l10n.php"))
                {
                    files.push(s.to_string());
                }
            }
        }
        files.sort();
        self.cache.insert(cache_key, files.clone());
        files
    }

    pub fn invalidate_mo_files_cache(&mut self, hook_type: &str, translation_types: &[&str]) {
        if hook_type != "translation" || translation_types.is_empty() {
            return;
        }
        for t in translation_types {
            let dir = match *t {
                "plugin" => format!("{}/plugins/", self.wp_lang_dir),
                "theme" => format!("{}/themes/", self.wp_lang_dir),
                _ => format!("{}/", self.wp_lang_dir),
            };
            let key = wprs_php::functions::md5_hex(dir.as_bytes());
            self.cache.remove(&key);
        }
    }

    pub fn get_paths_for_domain(&self, domain: &str) -> Vec<String> {
        let mut locations = vec![
            format!("{}/plugins", self.wp_lang_dir),
            format!("{}/themes", self.wp_lang_dir),
        ];
        if let Some(custom) = self.custom_paths.get(domain) {
            locations.push(custom.clone());
        }
        locations
    }

    pub fn get_path_from_lang_dir<C: HookContext>(
        &mut self,
        ctx: &mut C,
        domain: &str,
        locale: &str,
    ) -> Option<String> {
        let locations = self.get_paths_for_domain(domain);
        let mut found_location: Option<String> = None;

        'outer: for location in locations {
            let files = self.get_language_files_from_path(ctx, &location);
            let mo_path = format!("{location}/{domain}-{locale}.mo");
            let php_path = format!("{location}/{domain}-{locale}.l10n.php");
            let prefix = format!("{location}/");
            let domain_dash = format!("{domain}-");

            for file_path in files {
                let stripped = file_path.strip_prefix(&prefix).unwrap_or(&file_path);
                if !self.domains_with_translations.iter().any(|d| d == domain)
                    && stripped.starts_with(&domain_dash)
                {
                    self.domains_with_translations.push(domain.to_string());
                }
                if file_path == mo_path || file_path == php_path {
                    found_location = Some(format!("{}/", location.trim_end_matches('/')));
                    break 'outer;
                }
            }
        }

        if let Some(loc) = found_location {
            self.set(domain, locale, Some(&loc));
            return Some(loc);
        }

        if let Some(custom) = self.custom_paths.get(domain).cloned() {
            let fallback = format!("{}/", custom.trim_end_matches('/'));
            self.set(domain, locale, Some(&fallback));
            return Some(fallback);
        }

        self.set(domain, locale, None);
        None
    }
}

// ---------------------------------------------------------------------------
// WP_Translation_File, WP_Translation_File_MO, WP_Translation_File_PHP
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TranslationFileType {
    Mo,
    Php,
}

#[derive(Debug, Clone)]
pub struct WpTranslationFile {
    pub file: String,
    pub filetype: TranslationFileType,
    pub headers: BTreeMap<String, String>,
    pub entries: BTreeMap<String, String>,
    pub parsed: bool,
    pub error: Option<String>,
    pub uint32: Option<char>,
    plural_expr: Option<String>,
}

impl WpTranslationFile {
    pub const MAGIC_MARKER: u32 = 0x9504_12de;

    pub fn new(file: &str, filetype: TranslationFileType) -> Self {
        Self {
            file: file.to_string(),
            filetype,
            headers: BTreeMap::new(),
            entries: BTreeMap::new(),
            parsed: false,
            error: None,
            uint32: None,
            plural_expr: None,
        }
    }

    pub fn create(file: &str, filetype: Option<&str>) -> Option<Self> {
        if !Path::new(file).is_file() {
            return None;
        }
        let ext = match filetype {
            Some(ft) => ft.to_string(),
            None => file
                .rfind('.')
                .map(|pos| file[pos + 1..].to_string())
                .unwrap_or_default(),
        };
        match ext.as_str() {
            "mo" => Some(Self::new(file, TranslationFileType::Mo)),
            "php" => Some(Self::new(file, TranslationFileType::Php)),
            _ => None,
        }
    }

    pub fn transform(file: &str, filetype: &str) -> Option<Vec<u8>> {
        let mut source = Self::create(file, None)?;
        let target_type = match filetype {
            "mo" => TranslationFileType::Mo,
            "php" => TranslationFileType::Php,
            _ => return None,
        };
        let mut dest = Self::new("", target_type);
        if !dest.import(&mut source) {
            return None;
        }
        Some(dest.export())
    }

    pub fn headers(&mut self) -> &BTreeMap<String, String> {
        if !self.parsed {
            self.parse_file();
        }
        &self.headers
    }

    pub fn entries(&mut self) -> &BTreeMap<String, String> {
        if !self.parsed {
            self.parse_file();
        }
        &self.entries
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn get_file(&self) -> &str {
        &self.file
    }

    pub fn translate(&mut self, text: &str) -> Option<&str> {
        if !self.parsed {
            self.parse_file();
        }
        self.entries.get(text).map(String::as_str)
    }

    pub fn get_plural_expression_from_header(header: &str) -> String {
        let trimmed = header.trim();
        if let Some(pos) = trimmed.find("plural") {
            let rest = &trimmed[pos + 6..];
            if let Some(eq) = rest.find('=') {
                return rest[eq + 1..].trim().to_string();
            }
        }
        "n != 1".to_string()
    }

    pub fn make_plural_form_function(expression: &str) -> String {
        expression.trim().trim_end_matches(';').trim().to_string()
    }

    pub fn get_plural_form(&mut self, number: i64) -> usize {
        if !self.parsed {
            self.parse_file();
        }
        if self.plural_expr.is_none()
            && let Some(h) = self.headers.get("plural-forms")
        {
            let expr = Self::get_plural_expression_from_header(h);
            self.plural_expr = Some(Self::make_plural_form_function(&expr));
        }
        match self.plural_expr.as_deref() {
            Some("0") => 0,
            Some("n > 1") | Some("(n > 1)") => usize::from(number > 1),
            Some("n != 1") | Some("(n != 1)") | None => usize::from(number != 1),
            Some(_) => usize::from(number != 1),
        }
    }

    pub fn import(&mut self, source: &mut WpTranslationFile) -> bool {
        if source.error().is_some() {
            return false;
        }
        self.headers = source.headers().clone();
        self.entries = source.entries().clone();
        self.error = source.error().map(ToString::to_string);
        self.parsed = true;
        self.error.is_none()
    }

    pub fn detect_endian_and_validate_file(&mut self, header: &[u8]) -> Option<char> {
        if header.len() < 4 {
            self.error = Some("Magic marker does not exist".to_string());
            return None;
        }
        let b: [u8; 4] = [header[0], header[1], header[2], header[3]];
        let big = u32::from_be_bytes(b);
        let little = u32::from_le_bytes(b);
        if big == Self::MAGIC_MARKER {
            return Some('N');
        }
        if little == Self::MAGIC_MARKER {
            return Some('V');
        }
        self.error = Some("Magic marker does not exist".to_string());
        None
    }

    fn read_u32(bytes: &[u8], endian: char) -> u32 {
        let arr: [u8; 4] = [bytes[0], bytes[1], bytes[2], bytes[3]];
        if endian == 'N' {
            u32::from_be_bytes(arr)
        } else {
            u32::from_le_bytes(arr)
        }
    }

    fn write_u32(val: u32, endian: char, out: &mut Vec<u8>) {
        if endian == 'N' {
            out.extend_from_slice(&val.to_be_bytes());
        } else {
            out.extend_from_slice(&val.to_le_bytes());
        }
    }

    pub fn parse_file(&mut self) -> bool {
        self.parsed = true;
        match self.filetype {
            TranslationFileType::Mo => self.parse_mo_file(),
            TranslationFileType::Php => self.parse_php_file(),
        }
    }

    fn parse_mo_file(&mut self) -> bool {
        let Ok(contents) = std::fs::read(&self.file) else {
            return false;
        };
        if contents.len() < 28 {
            self.error = Some("Invalid data".to_string());
            return false;
        }
        let Some(endian) = self.detect_endian_and_validate_file(&contents[0..4]) else {
            return false;
        };
        self.uint32 = Some(endian);

        let rev = Self::read_u32(&contents[4..8], endian);
        let _total = Self::read_u32(&contents[8..12], endian);
        let orig_addr = Self::read_u32(&contents[12..16], endian) as usize;
        let trans_addr = Self::read_u32(&contents[16..20], endian) as usize;
        let _hash_len = Self::read_u32(&contents[20..24], endian);
        let hash_addr = Self::read_u32(&contents[24..28], endian) as usize;

        if rev > 0 {
            self.error = Some("Unsupported revision".to_string());
            return false;
        }
        if trans_addr > contents.len() || orig_addr > contents.len() || hash_addr > contents.len() {
            self.error = Some("Invalid data".to_string());
            return false;
        }

        let orig_len = trans_addr.saturating_sub(orig_addr);
        let count = orig_len / 8;
        for i in 0..count {
            let o_off = orig_addr + i * 8;
            let t_off = trans_addr + i * 8;
            if o_off + 8 > contents.len() || t_off + 8 > contents.len() {
                continue;
            }
            let o_len = Self::read_u32(&contents[o_off..o_off + 4], endian) as usize;
            let o_pos = Self::read_u32(&contents[o_off + 4..o_off + 8], endian) as usize;
            let t_len = Self::read_u32(&contents[t_off..t_off + 4], endian) as usize;
            let t_pos = Self::read_u32(&contents[t_off + 4..t_off + 8], endian) as usize;
            if o_pos + o_len > contents.len() || t_pos + t_len > contents.len() {
                continue;
            }
            let orig = String::from_utf8_lossy(&contents[o_pos..o_pos + o_len]).into_owned();
            let trans = String::from_utf8_lossy(&contents[t_pos..t_pos + t_len])
                .trim_end_matches('\0')
                .to_string();

            if orig.is_empty() {
                for line in trans.split('\n') {
                    if let Some((k, v)) = line.split_once(':') {
                        self.headers
                            .insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
                    }
                }
            } else {
                let singular = orig.split('\0').next().unwrap_or("").to_string();
                self.entries.insert(singular, trans);
            }
        }
        true
    }

    fn parse_php_file(&mut self) -> bool {
        let Ok(contents) = std::fs::read_to_string(&self.file) else {
            self.error = Some("Invalid data".to_string());
            return false;
        };
        let Some(start) = contents.find('[') else {
            self.error = Some("Invalid data".to_string());
            return false;
        };
        let Some(end) = contents.rfind(']') else {
            self.error = Some("Invalid data".to_string());
            return false;
        };
        let body = &contents[start + 1..end];
        let mut idx = 0usize;
        let bytes = body.as_bytes();
        while idx < bytes.len() {
            while idx < bytes.len() && (bytes[idx].is_ascii_whitespace() || bytes[idx] == b',') {
                idx += 1;
            }
            if idx >= bytes.len() {
                break;
            }
            let Some((key, next_idx)) = Self::parse_php_string(body, idx) else {
                break;
            };
            idx = next_idx;
            while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
                idx += 1;
            }
            if !body[idx..].starts_with("=>") {
                break;
            }
            idx += 2;
            while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
                idx += 1;
            }
            if key == "messages" && idx < bytes.len() && bytes[idx] == b'[' {
                idx += 1;
                while idx < bytes.len() && bytes[idx] != b']' {
                    while idx < bytes.len()
                        && (bytes[idx].is_ascii_whitespace() || bytes[idx] == b',')
                    {
                        idx += 1;
                    }
                    if idx >= bytes.len() || bytes[idx] == b']' {
                        break;
                    }
                    let Some((mk, ni)) = Self::parse_php_string(body, idx) else {
                        break;
                    };
                    idx = ni;
                    while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
                        idx += 1;
                    }
                    if !body[idx..].starts_with("=>") {
                        break;
                    }
                    idx += 2;
                    while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
                        idx += 1;
                    }
                    let Some((mv, ni2)) = Self::parse_php_string(body, idx) else {
                        break;
                    };
                    idx = ni2;
                    self.entries.insert(mk, mv);
                }
                if idx < bytes.len() && bytes[idx] == b']' {
                    idx += 1;
                }
            } else if let Some((val, ni)) = Self::parse_php_string(body, idx) {
                idx = ni;
                self.headers.insert(key.to_ascii_lowercase(), val);
            } else {
                break;
            }
        }
        true
    }

    fn parse_php_string(src: &str, start: usize) -> Option<(String, usize)> {
        let b = src.as_bytes();
        if start >= b.len() || b[start] != b'\'' {
            return None;
        }
        let mut out = String::new();
        let mut i = start + 1;
        while i < b.len() {
            if b[i] == b'\\' && i + 1 < b.len() {
                out.push(b[i + 1] as char);
                i += 2;
            } else if b[i] == b'\'' {
                return Some((out, i + 1));
            } else {
                let ch = src[i..].chars().next()?;
                out.push(ch);
                i += ch.len_utf8();
            }
        }
        None
    }

    pub fn export(&mut self) -> Vec<u8> {
        match self.filetype {
            TranslationFileType::Mo => self.export_mo(),
            TranslationFileType::Php => self.export_php().into_bytes(),
        }
    }

    fn export_mo(&mut self) -> Vec<u8> {
        let mut headers_string = String::new();
        for (h, v) in &self.headers {
            headers_string.push_str(&format!("{h}: {v}\n"));
        }
        let mut all_entries: Vec<(String, String)> = Vec::with_capacity(self.entries.len() + 1);
        all_entries.push((String::new(), headers_string));
        for (k, v) in &self.entries {
            all_entries.push((k.clone(), v.clone()));
        }

        let entry_count = all_entries.len() as u32;
        let endian = self.uint32.unwrap_or('V');
        self.uint32 = Some(endian);

        let bytes_for_entries = entry_count * 8;
        let originals_addr = 28u32;
        let translations_addr = originals_addr + bytes_for_entries;
        let hash_addr = translations_addr + bytes_for_entries;
        let mut entry_offsets = hash_addr;

        let mut out = Vec::new();
        Self::write_u32(Self::MAGIC_MARKER, endian, &mut out);
        Self::write_u32(0, endian, &mut out);
        Self::write_u32(entry_count, endian, &mut out);
        Self::write_u32(originals_addr, endian, &mut out);
        Self::write_u32(translations_addr, endian, &mut out);
        Self::write_u32(0, endian, &mut out);
        Self::write_u32(hash_addr, endian, &mut out);

        let mut o_entries = Vec::new();
        let mut t_entries = Vec::new();
        let mut o_addr = Vec::new();
        let mut t_addr = Vec::new();

        for (orig, _) in &all_entries {
            let len = orig.len() as u32;
            Self::write_u32(len, endian, &mut o_addr);
            Self::write_u32(entry_offsets, endian, &mut o_addr);
            entry_offsets += len + 1;
            o_entries.extend_from_slice(orig.as_bytes());
            o_entries.push(0);
        }
        for (_, trans) in &all_entries {
            let len = trans.len() as u32;
            Self::write_u32(len, endian, &mut t_addr);
            Self::write_u32(entry_offsets, endian, &mut t_addr);
            entry_offsets += len + 1;
            t_entries.extend_from_slice(trans.as_bytes());
            t_entries.push(0);
        }

        out.extend_from_slice(&o_addr);
        out.extend_from_slice(&t_addr);
        out.extend_from_slice(&o_entries);
        out.extend_from_slice(&t_entries);
        out
    }

    pub fn var_export_string(s: &str) -> String {
        let escaped = s.replace('\\', "\\\\").replace('\'', "\\'");
        format!("'{escaped}'")
    }

    fn export_php(&self) -> String {
        let mut top_parts = Vec::new();
        for (k, v) in &self.headers {
            top_parts.push(format!(
                "{}=>{}",
                Self::var_export_string(k),
                Self::var_export_string(v)
            ));
        }
        let mut msg_parts = Vec::new();
        for (k, v) in &self.entries {
            msg_parts.push(format!(
                "{}=>{}",
                Self::var_export_string(k),
                Self::var_export_string(v)
            ));
        }
        top_parts.push(format!("'messages'=>[{}]", msg_parts.join(",")));
        format!("<?php\nreturn [{}];\n", top_parts.join(","))
    }
}

// ---------------------------------------------------------------------------
// WP_Translation_Controller (wp-includes/l10n/class-wp-translation-controller.php)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct WpTranslationController {
    current_locale: String,
    loaded_translations: BTreeMap<String, BTreeMap<String, Vec<WpTranslationFile>>>,
    loaded_files: BTreeMap<String, BTreeMap<String, BTreeMap<String, bool>>>,
}

impl Default for WpTranslationController {
    fn default() -> Self {
        Self::get_instance()
    }
}

impl WpTranslationController {
    pub fn get_instance() -> Self {
        Self {
            current_locale: "en_US".to_string(),
            loaded_translations: BTreeMap::new(),
            loaded_files: BTreeMap::new(),
        }
    }

    pub fn get_locale(&self) -> &str {
        &self.current_locale
    }

    pub fn set_locale(&mut self, locale: &str) {
        self.current_locale = locale.to_string();
    }

    pub fn load_file(
        &mut self,
        translation_file: &str,
        textdomain: &str,
        locale: Option<&str>,
    ) -> bool {
        let loc = locale.unwrap_or(&self.current_locale).to_string();
        let Ok(canon) = std::fs::canonicalize(translation_file) else {
            return false;
        };
        let path_str = canon.to_string_lossy().into_owned();

        if let Some(true) = self
            .loaded_files
            .get(&path_str)
            .and_then(|m| m.get(&loc))
            .and_then(|m| m.get(textdomain))
        {
            return true;
        }

        let Some(file) = WpTranslationFile::create(&path_str, None) else {
            self.loaded_files
                .entry(path_str)
                .or_default()
                .entry(loc)
                .or_default()
                .insert(textdomain.to_string(), false);
            return false;
        };

        self.loaded_files
            .entry(path_str)
            .or_default()
            .entry(loc.clone())
            .or_default()
            .insert(textdomain.to_string(), true);

        self.loaded_translations
            .entry(loc)
            .or_default()
            .entry(textdomain.to_string())
            .or_default()
            .push(file);
        true
    }

    pub fn unload_file(&mut self, file: &str, textdomain: &str, locale: Option<&str>) -> bool {
        let target = std::fs::canonicalize(file)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|_| file.to_string());

        if let Some(loc) = locale {
            if let Some(list) = self
                .loaded_translations
                .get_mut(loc)
                .and_then(|m| m.get_mut(textdomain))
                && let Some(pos) = list.iter().position(|f| f.get_file() == target)
            {
                let removed = list.remove(pos);
                if let Some(m) = self
                    .loaded_files
                    .get_mut(removed.get_file())
                    .and_then(|m| m.get_mut(loc))
                {
                    m.remove(textdomain);
                }
                return true;
            }
            return true;
        }

        let locales: Vec<String> = self.loaded_translations.keys().cloned().collect();
        for loc in locales {
            if let Some(list) = self
                .loaded_translations
                .get_mut(&loc)
                .and_then(|m| m.get_mut(textdomain))
                && let Some(pos) = list.iter().position(|f| f.get_file() == target)
            {
                let removed = list.remove(pos);
                if let Some(m) = self
                    .loaded_files
                    .get_mut(removed.get_file())
                    .and_then(|m| m.get_mut(&loc))
                {
                    m.remove(textdomain);
                }
                return true;
            }
        }
        false
    }

    pub fn unload_textdomain(&mut self, textdomain: &str, locale: Option<&str>) -> bool {
        let mut unloaded = false;
        if let Some(loc) = locale {
            if let Some(domains) = self.loaded_translations.get_mut(loc)
                && let Some(files) = domains.remove(textdomain)
            {
                unloaded = true;
                for f in files {
                    if let Some(m) = self
                        .loaded_files
                        .get_mut(f.get_file())
                        .and_then(|m| m.get_mut(loc))
                    {
                        m.remove(textdomain);
                    }
                }
            }
            return unloaded;
        }

        let locales: Vec<String> = self.loaded_translations.keys().cloned().collect();
        for loc in locales {
            if let Some(domains) = self.loaded_translations.get_mut(&loc)
                && let Some(files) = domains.remove(textdomain)
            {
                unloaded = true;
                for f in files {
                    if let Some(m) = self
                        .loaded_files
                        .get_mut(f.get_file())
                        .and_then(|m| m.get_mut(&loc))
                    {
                        m.remove(textdomain);
                    }
                }
            }
        }
        unloaded
    }

    pub fn is_textdomain_loaded(&self, textdomain: &str, locale: Option<&str>) -> bool {
        let loc = locale.unwrap_or(&self.current_locale);
        self.loaded_translations
            .get(loc)
            .and_then(|m| m.get(textdomain))
            .is_some_and(|v| !v.is_empty())
    }

    pub fn normalize_header(header: &str) -> String {
        header
            .split('-')
            .map(|part| {
                let mut chars = part.chars();
                match chars.next() {
                    Some(c) => format!("{}{}", c.to_ascii_uppercase(), chars.as_str()),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join("-")
    }

    pub fn get_files_mut(
        &mut self,
        textdomain: &str,
        locale: Option<&str>,
    ) -> Option<&mut Vec<WpTranslationFile>> {
        let loc = locale.unwrap_or(&self.current_locale).to_string();
        self.loaded_translations
            .get_mut(&loc)
            .and_then(|m| m.get_mut(textdomain))
    }

    pub fn get_headers(&mut self, textdomain: &str) -> BTreeMap<String, String> {
        let mut headers = BTreeMap::new();
        if let Some(files) = self.get_files_mut(textdomain, None) {
            for f in files.iter_mut() {
                for (h, v) in f.headers().clone() {
                    headers.insert(Self::normalize_header(&h), v);
                }
            }
        }
        headers
    }

    pub fn get_entries(&mut self, textdomain: &str) -> BTreeMap<String, String> {
        let mut entries = BTreeMap::new();
        if let Some(files) = self.get_files_mut(textdomain, None) {
            for f in files.iter_mut() {
                for (k, v) in f.entries().clone() {
                    entries.insert(k, v);
                }
            }
        }
        entries
    }

    pub fn locate_translation(
        &mut self,
        singular: &str,
        textdomain: &str,
        locale: Option<&str>,
    ) -> Option<(Vec<String>, usize)> {
        let loc = locale.unwrap_or(&self.current_locale).to_string();
        let files = self
            .loaded_translations
            .get_mut(&loc)
            .and_then(|m| m.get_mut(textdomain))?;
        for (idx, f) in files.iter_mut().enumerate() {
            if let Some(t) = f.translate(singular) {
                let parts = t.split('\0').map(ToString::to_string).collect();
                return Some((parts, idx));
            }
        }
        None
    }

    pub fn translate(
        &mut self,
        text: &str,
        context: &str,
        textdomain: &str,
        locale: Option<&str>,
    ) -> Option<String> {
        let key = if context.is_empty() {
            text.to_string()
        } else {
            format!("{context}\x04{text}")
        };
        let (entries, _) = self.locate_translation(&key, textdomain, locale)?;
        entries.into_iter().next()
    }

    pub fn translate_plural(
        &mut self,
        singular: &str,
        plural: &str,
        number: i64,
        context: &str,
        textdomain: &str,
        locale: Option<&str>,
    ) -> Option<String> {
        let ctx_prefix = if context.is_empty() {
            String::new()
        } else {
            format!("{context}\x04")
        };
        let combined = format!("{ctx_prefix}{singular}\0{plural}");
        let found = self
            .locate_translation(&combined, textdomain, locale)
            .or_else(|| {
                let single_key = format!("{ctx_prefix}{singular}");
                self.locate_translation(&single_key, textdomain, locale)
            })?;
        let (entries, file_idx) = found;
        let loc = locale.unwrap_or(&self.current_locale).to_string();
        let form = self
            .loaded_translations
            .get_mut(&loc)
            .and_then(|m| m.get_mut(textdomain))
            .and_then(|v| v.get_mut(file_idx))
            .map(|f| f.get_plural_form(number))
            .unwrap_or(0);
        entries.get(form).or_else(|| entries.first()).cloned()
    }

    pub fn has_translation(
        &mut self,
        singular: &str,
        textdomain: &str,
        locale: Option<&str>,
    ) -> bool {
        self.locate_translation(singular, textdomain, locale)
            .is_some()
    }
}

// ---------------------------------------------------------------------------
// WP_Translations (wp-includes/l10n/class-wp-translations.php)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranslationEntry {
    pub singular: String,
    pub context: Option<String>,
    pub translations: Vec<String>,
    pub is_plural: bool,
}

#[derive(Debug, Clone)]
pub struct WpTranslations {
    pub textdomain: String,
}

impl WpTranslations {
    pub fn new(textdomain: &str) -> Self {
        Self {
            textdomain: textdomain.to_string(),
        }
    }

    pub fn make_entry(original: &str, translations: &str) -> TranslationEntry {
        let (context, singular) = match original.split_once('\x04') {
            Some((ctx, s)) => (Some(ctx.to_string()), s.to_string()),
            None => (None, original.to_string()),
        };
        let parts: Vec<String> = translations.split('\0').map(ToString::to_string).collect();
        let is_plural = parts.len() > 1;
        TranslationEntry {
            singular,
            context,
            translations: parts,
            is_plural,
        }
    }

    pub fn get_entries_prop(
        &self,
        controller: &mut WpTranslationController,
    ) -> Vec<TranslationEntry> {
        controller
            .get_entries(&self.textdomain)
            .into_iter()
            .map(|(orig, trans)| Self::make_entry(&orig, &trans))
            .collect()
    }

    pub fn get_headers_prop(
        &self,
        controller: &mut WpTranslationController,
    ) -> BTreeMap<String, String> {
        controller.get_headers(&self.textdomain)
    }

    pub fn translate(
        &self,
        controller: &mut WpTranslationController,
        singular: Option<&str>,
        context: &str,
    ) -> Option<String> {
        let s = singular?;
        Some(
            controller
                .translate(s, context, &self.textdomain, None)
                .unwrap_or_else(|| s.to_string()),
        )
    }

    pub fn translate_plural(
        &self,
        controller: &mut WpTranslationController,
        singular: Option<&str>,
        plural: Option<&str>,
        count: i64,
        context: &str,
    ) -> Option<String> {
        let s = singular?;
        let p = match plural {
            Some(p) => p,
            None => return Some(s.to_string()),
        };
        if let Some(t) = controller.translate_plural(s, p, count, context, &self.textdomain, None) {
            return Some(t);
        }
        Some(if count == 1 {
            s.to_string()
        } else {
            p.to_string()
        })
    }
}
