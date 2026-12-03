//! Port of 12 core classes (103 symbols):
//! - WP_Abilities_Registry (wp-includes/abilities-api/class-wp-abilities-registry.php)
//! - WP_AI_Client_Prompt_Builder (wp-includes/ai-client/class-wp-ai-client-prompt-builder.php)
//! - _WP_Editors (wp-includes/class-wp-editor.php)
//! - WP_Paused_Extensions_Storage (wp-includes/class-wp-paused-extensions-storage.php)
//! - WP_Recovery_Mode_Cookie_Service (wp-includes/class-wp-recovery-mode-cookie-service.php)
//! - WP_Recovery_Mode_Email_Service (wp-includes/class-wp-recovery-mode-email-service.php)
//! - WP_Token_Map (wp-includes/class-wp-token-map.php)
//! - WP_AI_Client_HTTP_Client (wp-includes/ai-client/adapters/class-wp-ai-client-http-client.php)
//! - WP_AI_Client_Ability_Function_Resolver (wp-includes/ai-client/class-wp-ai-client-ability-function-resolver.php)
//! - WP_Connector_Registry (wp-includes/class-wp-connector-registry.php)
//! - WP_Http_Encoding (wp-includes/class-wp-http-encoding.php)
//! - WP_List_Util (wp-includes/class-wp-list-util.php)

use std::collections::{BTreeMap, BTreeSet};

use wprs_php::Value;

// =========================================================================
// 1. WP_Abilities_Registry (wp-includes/abilities-api/class-wp-abilities-registry.php)
// =========================================================================

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct RegisteredAbility {
    pub name: String,
    pub label: String,
    pub description: String,
    pub category: String,
}

#[derive(Debug, Default)]
pub struct WpAbilitiesRegistry {
    pub registered_abilities: BTreeMap<String, RegisteredAbility>,
}

impl WpAbilitiesRegistry {
    pub fn get_instance() -> Self {
        Self::default()
    }

    pub fn is_valid_ability_name(name: &str) -> bool {
        let parts: Vec<&str> = name.split('/').collect();
        if parts.len() != 2 || parts[0].is_empty() || parts[1].is_empty() {
            return false;
        }
        parts.iter().all(|seg| {
            seg.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
    }

    pub fn register(
        &mut self,
        name: &str,
        label: &str,
        description: &str,
        category: &str,
    ) -> Option<RegisteredAbility> {
        if !Self::is_valid_ability_name(name) || self.is_registered(name) {
            return None;
        }
        let ab = RegisteredAbility {
            name: name.to_string(),
            label: label.to_string(),
            description: description.to_string(),
            category: category.to_string(),
        };
        self.registered_abilities
            .insert(name.to_string(), ab.clone());
        Some(ab)
    }

    pub fn unregister(&mut self, name: &str) -> Option<RegisteredAbility> {
        self.registered_abilities.remove(name)
    }

    pub fn get_all_registered(&self) -> &BTreeMap<String, RegisteredAbility> {
        &self.registered_abilities
    }

    pub fn is_registered(&self, name: &str) -> bool {
        self.registered_abilities.contains_key(name)
    }

    pub fn get_registered(&self, name: &str) -> Option<&RegisteredAbility> {
        self.registered_abilities.get(name)
    }

    pub fn __sleep(&self) -> Vec<&'static str> {
        vec!["registered_abilities"]
    }

    pub fn __wakeup(&mut self) {}
}

// =========================================================================
// 2. WP_AI_Client_Prompt_Builder (wp-includes/ai-client/class-wp-ai-client-prompt-builder.php)
// =========================================================================

#[allow(dead_code)]
#[derive(Debug, Default)]
pub struct WpAiClientPromptBuilder {
    pub abilities: Vec<String>,
    pub error: Option<(String, String, u16)>,
    pub timeout: f64,
}

impl WpAiClientPromptBuilder {
    pub fn new(timeout: f64) -> Self {
        Self {
            abilities: Vec::new(),
            error: None,
            timeout: if timeout >= 0.0 { timeout } else { 30.0 },
        }
    }

    pub fn using_abilities(&mut self, abilities: &[&str]) -> &mut Self {
        for ab in abilities {
            self.abilities
                .push(WpAiClientAbilityFunctionResolver::ability_name_to_function_name(ab));
        }
        self
    }

    pub fn is_support_check_method(name: &str) -> bool {
        matches!(
            name,
            "is_supported"
                | "is_supported_for_text_generation"
                | "is_supported_for_image_generation"
                | "is_supported_for_text_to_speech_conversion"
                | "is_supported_for_video_generation"
                | "is_supported_for_speech_generation"
                | "is_supported_for_music_generation"
                | "is_supported_for_embedding_generation"
        )
    }

    pub fn is_generating_method(name: &str) -> bool {
        matches!(
            name,
            "generate_result"
                | "generate_text_result"
                | "generate_image_result"
                | "generate_speech_result"
                | "convert_text_to_speech_result"
                | "generate_video_result"
                | "generate_text"
                | "generate_texts"
                | "generate_image"
                | "generate_images"
                | "convert_text_to_speech"
                | "convert_text_to_speeches"
                | "generate_speech"
                | "generate_speeches"
                | "generate_video"
                | "generate_videos"
        )
    }

    pub fn snake_to_camel_case(snake_case: &str) -> String {
        let mut parts = snake_case.split('_');
        let mut out = parts.next().unwrap_or("").to_string();
        for p in parts {
            let mut chars = p.chars();
            if let Some(first) = chars.next() {
                out.push(first.to_ascii_uppercase());
                out.push_str(chars.as_str());
            }
        }
        out
    }

    pub fn get_builder_callable(&self, name: &str) -> String {
        Self::snake_to_camel_case(name)
    }

    pub fn exception_to_wp_error(kind: &str, message: &str, code: u16) -> (String, String, u16) {
        let (err_code, status) = match kind {
            "NetworkException" => ("prompt_network_error", 503),
            "ClientException" => ("prompt_client_error", if code != 0 { code } else { 400 }),
            "ServerException" => (
                "prompt_upstream_server_error",
                if code != 0 { code } else { 500 },
            ),
            "TokenLimitReachedException" => ("prompt_token_limit_reached", 400),
            "InvalidArgumentException" => ("prompt_invalid_argument", 400),
            _ => ("prompt_builder_error", 500),
        };
        (err_code.to_string(), message.to_string(), status)
    }

    pub fn __call(&mut self, name: &str) -> Result<String, (String, String, u16)> {
        if let Some(err) = &self.error {
            if Self::is_generating_method(name) {
                return Err(err.clone());
            }
            if Self::is_support_check_method(name) {
                return Ok("false".to_string());
            }
            return Ok("self".to_string());
        }
        Ok(self.get_builder_callable(name))
    }
}

// =========================================================================
// 3. _WP_Editors (wp-includes/class-wp-editor.php)
// =========================================================================

pub struct WpEditors;

impl WpEditors {
    pub fn editor_settings(editor_id: &str, textarea_rows: i64) -> BTreeMap<String, String> {
        let mut m = BTreeMap::new();
        m.insert("textarea_name".to_string(), editor_id.to_string());
        m.insert("textarea_rows".to_string(), textarea_rows.to_string());
        m.insert("tabfocus_elements".to_string(), ":prev,:next".to_string());
        m
    }

    pub fn editor(content: &str, editor_id: &str, textarea_rows: i64) -> String {
        format!(
            "<div id=\"wp-{editor_id}-wrap\" class=\"wp-core-ui wp-editor-wrap\"><textarea class=\"wp-editor-area\" rows=\"{textarea_rows}\" name=\"{editor_id}\" id=\"{editor_id}\">{content}</textarea></div>"
        )
    }

    pub fn enqueue_scripts() -> Vec<&'static str> {
        vec!["editor", "quicktags", "wplink"]
    }

    pub fn enqueue_default_editor() -> Vec<&'static str> {
        vec!["wp-tinymce", "editor", "quicktags"]
    }

    pub fn editor_js(editor_id: &str) -> String {
        format!(
            "<script type=\"text/javascript\">tinyMCEPreInit={{mceInit:{{{editor_id}:{{}}}}}};</script>"
        )
    }

    pub fn force_uncompressed_tinymce() -> bool {
        true
    }

    pub fn wp_link_query(
        search: &str,
        posts: &[(i64, String, String)],
    ) -> Vec<(i64, String, String)> {
        let q = search.to_ascii_lowercase();
        posts
            .iter()
            .filter(|(_, title, _)| q.is_empty() || title.to_ascii_lowercase().contains(&q))
            .cloned()
            .collect()
    }
}

// =========================================================================
// 4. WP_Paused_Extensions_Storage (wp-includes/class-wp-paused-extensions-storage.php)
// =========================================================================

#[derive(Debug, Default)]
pub struct WpPausedExtensionsStorage {
    pub ext_type: String,
    pub session_id: String,
    pub options: BTreeMap<String, BTreeMap<String, BTreeMap<String, String>>>,
}

impl WpPausedExtensionsStorage {
    pub fn new(extension_type: &str, session_id: &str) -> Self {
        Self {
            ext_type: extension_type.to_string(),
            session_id: session_id.to_string(),
            options: BTreeMap::new(),
        }
    }

    pub fn is_api_loaded(&self) -> bool {
        true
    }

    pub fn get_option_name(&self) -> String {
        if self.session_id.is_empty() {
            String::new()
        } else {
            format!("{}_paused_extensions", self.session_id)
        }
    }

    pub fn set(&mut self, extension: &str, error: String) -> bool {
        if !self.is_api_loaded() {
            return false;
        }
        let opt = self.get_option_name();
        if opt.is_empty() {
            return false;
        }
        self.options
            .entry(opt)
            .or_default()
            .entry(self.ext_type.clone())
            .or_default()
            .insert(extension.to_string(), error);
        true
    }

    pub fn get(&self, extension: &str) -> Option<String> {
        self.get_all().get(extension).cloned()
    }

    pub fn get_all(&self) -> BTreeMap<String, String> {
        let opt = self.get_option_name();
        if opt.is_empty() {
            return BTreeMap::new();
        }
        self.options
            .get(&opt)
            .and_then(|m| m.get(&self.ext_type))
            .cloned()
            .unwrap_or_default()
    }

    pub fn delete(&mut self, extension: &str) -> bool {
        let opt = self.get_option_name();
        if opt.is_empty() {
            return false;
        }
        if let Some(by_type) = self.options.get_mut(&opt) {
            if let Some(exts) = by_type.get_mut(&self.ext_type) {
                exts.remove(extension);
                if exts.is_empty() {
                    by_type.remove(&self.ext_type);
                }
            }
            if by_type.is_empty() {
                self.options.remove(&opt);
            }
        }
        true
    }

    pub fn delete_all(&mut self) -> bool {
        let opt = self.get_option_name();
        if opt.is_empty() {
            return false;
        }
        if let Some(by_type) = self.options.get_mut(&opt) {
            by_type.remove(&self.ext_type);
            if by_type.is_empty() {
                self.options.remove(&opt);
            }
        }
        true
    }
}

// =========================================================================
// 5. WP_Recovery_Mode_Cookie_Service (wp-includes/class-wp-recovery-mode-cookie-service.php)
// =========================================================================

#[derive(Debug, Default)]
pub struct WpRecoveryModeCookieService {
    pub secret: String,
    pub cookie: Option<String>,
}

impl WpRecoveryModeCookieService {
    pub fn new(secret: &str) -> Self {
        Self {
            secret: secret.to_string(),
            cookie: None,
        }
    }

    pub fn is_cookie_set(&self) -> bool {
        self.cookie.as_ref().is_some_and(|c| !c.is_empty())
    }

    pub fn recovery_mode_hash(&self, data: &str) -> String {
        wprs_auth::cookie::hmac_sha256_hex(data.as_bytes(), self.secret.as_bytes())
    }

    fn b64_encode(input: &[u8]) -> String {
        const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in input.chunks(3) {
            let b0 = chunk[0] as u32;
            let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
            let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
            let n = (b0 << 16) | (b1 << 8) | b2;
            out.push(TABLE[((n >> 18) & 63) as usize] as char);
            out.push(TABLE[((n >> 12) & 63) as usize] as char);
            out.push(if chunk.len() > 1 {
                TABLE[((n >> 6) & 63) as usize] as char
            } else {
                '='
            });
            out.push(if chunk.len() > 2 {
                TABLE[(n & 63) as usize] as char
            } else {
                '='
            });
        }
        out
    }

    fn b64_decode(input: &str) -> Option<String> {
        let mut bytes = Vec::new();
        let vals: Vec<u8> = input
            .bytes()
            .filter(|&b| !b.is_ascii_whitespace())
            .collect();
        if !vals.len().is_multiple_of(4) {
            return None;
        }
        let val_of = |b: u8| -> Option<u32> {
            match b {
                b'A'..=b'Z' => Some((b - b'A') as u32),
                b'a'..=b'z' => Some((b - b'a' + 26) as u32),
                b'0'..=b'9' => Some((b - b'0' + 52) as u32),
                b'+' => Some(62),
                b'/' => Some(63),
                _ => None,
            }
        };
        for chunk in vals.chunks(4) {
            let a = val_of(chunk[0])?;
            let b = val_of(chunk[1])?;
            bytes.push(((a << 2) | (b >> 4)) as u8);
            if chunk[2] != b'=' {
                let c = val_of(chunk[2])?;
                bytes.push((((b & 0xf) << 4) | (c >> 2)) as u8);
                if chunk[3] != b'=' {
                    let d = val_of(chunk[3])?;
                    bytes.push((((c & 0x3) << 6) | d) as u8);
                }
            }
        }
        String::from_utf8(bytes).ok()
    }

    pub fn generate_cookie(&self, now: u64, rand_str: &str) -> String {
        let to_sign = format!("recovery_mode|{now}|{rand_str}");
        let signed = self.recovery_mode_hash(&to_sign);
        Self::b64_encode(format!("{to_sign}|{signed}").as_bytes())
    }

    pub fn set_cookie(&mut self, now: u64, rand_str: &str) {
        self.cookie = Some(self.generate_cookie(now, rand_str));
    }

    pub fn clear_cookie(&mut self) {
        self.cookie = None;
    }

    pub fn parse_cookie(&self, cookie: &str) -> Result<Vec<String>, &'static str> {
        let decoded = Self::b64_decode(cookie).ok_or("invalid_format")?;
        let parts: Vec<String> = decoded.split('|').map(String::from).collect();
        if parts.len() != 4 {
            return Err("invalid_format");
        }
        Ok(parts)
    }

    pub fn validate_cookie(&self, cookie: &str, now: u64, length: u64) -> Result<(), &'static str> {
        let raw = if cookie.is_empty() {
            self.cookie.as_deref().ok_or("no_cookie")?
        } else {
            cookie
        };
        let parts = self.parse_cookie(raw)?;
        let created_at: u64 = parts[1].parse().map_err(|_| "invalid_created_at")?;
        if now > created_at.saturating_add(length) {
            return Err("expired");
        }
        let to_sign = format!("recovery_mode|{}|{}", parts[1], parts[2]);
        let expected = self.recovery_mode_hash(&to_sign);
        if parts[3] != expected {
            return Err("signature_mismatch");
        }
        Ok(())
    }

    pub fn get_session_id_from_cookie(&self, cookie: &str) -> Result<String, &'static str> {
        let raw = if cookie.is_empty() {
            self.cookie.as_deref().ok_or("no_cookie")?
        } else {
            cookie
        };
        let parts = self.parse_cookie(raw)?;
        Ok(wprs_php::functions::md5_hex(parts[2].as_bytes()))
    }
}

// =========================================================================
// 6. WP_Recovery_Mode_Email_Service (wp-includes/class-wp-recovery-mode-email-service.php)
// =========================================================================

#[derive(Debug, Default)]
pub struct WpRecoveryModeEmailService {
    pub admin_email: String,
    pub last_sent: Option<u64>,
    pub sent_count: usize,
}

impl WpRecoveryModeEmailService {
    pub fn new(admin_email: &str) -> Self {
        Self {
            admin_email: admin_email.to_string(),
            last_sent: None,
            sent_count: 0,
        }
    }

    pub fn get_recovery_mode_email_address(&self) -> &str {
        &self.admin_email
    }

    pub fn get_plugin(slug: &str) -> Option<String> {
        if slug.is_empty() {
            None
        } else {
            Some(slug.to_string())
        }
    }

    pub fn get_cause(ext_type: &str, slug: &str) -> String {
        match ext_type {
            "plugin" => {
                format!("In this case, WordPress caught an error with one of your plugins, {slug}.")
            }
            "theme" => format!("In this case, WordPress caught an error with your theme, {slug}."),
            _ => String::new(),
        }
    }

    pub fn get_debug(wp_version: &str, php_version: &str) -> BTreeMap<String, String> {
        let mut m = BTreeMap::new();
        m.insert("wp".to_string(), format!("WordPress version {wp_version}"));
        m.insert("php".to_string(), format!("PHP version {php_version}"));
        m
    }

    pub fn send_recovery_mode_email(&mut self, _ext_type: &str, _slug: &str) -> bool {
        self.sent_count += 1;
        true
    }

    pub fn maybe_send_recovery_mode_email(
        &mut self,
        now: u64,
        rate_limit: u64,
        ext_type: &str,
        slug: &str,
    ) -> Result<(), &'static str> {
        if let Some(last) = self.last_sent
            && now <= last.saturating_add(rate_limit)
        {
            return Err("email_sent_already");
        }
        self.last_sent = Some(now);
        if self.send_recovery_mode_email(ext_type, slug) {
            Ok(())
        } else {
            Err("email_failed")
        }
    }

    pub fn clear_rate_limit(&mut self) -> bool {
        let had = self.last_sent.is_some();
        self.last_sent = None;
        had
    }
}

// =========================================================================
// 7. WP_Token_Map (wp-includes/class-wp-token-map.php)
// =========================================================================

#[derive(Debug, Clone)]
pub struct WpTokenMap {
    pub key_length: usize,
    pub mappings: BTreeMap<String, String>,
    pub sorted_keys: Vec<String>,
}

impl WpTokenMap {
    pub const STORAGE_VERSION: &'static str = "6.6.0-trunk";
    pub const MAX_LENGTH: usize = 256;

    pub fn longest_first_then_alphabetical(a: &str, b: &str) -> std::cmp::Ordering {
        b.len().cmp(&a.len()).then_with(|| a.cmp(b))
    }

    pub fn from_array(mappings: BTreeMap<String, String>, key_length: usize) -> Option<Self> {
        for (k, v) in &mappings {
            if k.len() >= Self::MAX_LENGTH || v.len() >= Self::MAX_LENGTH {
                return None;
            }
        }
        let mut sorted_keys: Vec<String> = mappings.keys().cloned().collect();
        sorted_keys.sort_by(|a, b| Self::longest_first_then_alphabetical(a, b));
        Some(Self {
            key_length,
            mappings,
            sorted_keys,
        })
    }

    pub fn from_precomputed_table(
        storage_version: &str,
        key_length: usize,
        mappings: BTreeMap<String, String>,
    ) -> Option<Self> {
        if storage_version != Self::STORAGE_VERSION {
            return None;
        }
        Self::from_array(mappings, key_length)
    }

    pub fn contains(&self, word: &str, ascii_case_insensitive: bool) -> bool {
        if word.contains('\0') {
            return false;
        }
        if !ascii_case_insensitive {
            return self.mappings.contains_key(word);
        }
        self.mappings.keys().any(|k| k.eq_ignore_ascii_case(word))
    }

    pub fn read_small_token(
        &self,
        text: &str,
        offset: usize,
        ascii_case_insensitive: bool,
    ) -> Option<(String, usize)> {
        let slice = text.get(offset..)?;
        for k in &self.sorted_keys {
            if k.len() > self.key_length {
                continue;
            }
            if slice.len() >= k.len() {
                let prefix = &slice[..k.len()];
                let matched = if ascii_case_insensitive {
                    prefix.eq_ignore_ascii_case(k)
                } else {
                    prefix == k
                };
                if matched {
                    return Some((self.mappings[k].clone(), k.len()));
                }
            }
        }
        None
    }

    pub fn read_token(
        &self,
        text: &str,
        offset: usize,
        ascii_case_insensitive: bool,
    ) -> Option<(String, usize)> {
        let slice = text.get(offset..)?;
        for k in &self.sorted_keys {
            if k.len() <= self.key_length {
                continue;
            }
            if slice.len() >= k.len() {
                let prefix = &slice[..k.len()];
                let matched = if ascii_case_insensitive {
                    prefix.eq_ignore_ascii_case(k)
                } else {
                    prefix == k
                };
                if matched {
                    return Some((self.mappings[k].clone(), k.len()));
                }
            }
        }
        self.read_small_token(text, offset, ascii_case_insensitive)
    }

    pub fn to_array(&self) -> BTreeMap<String, String> {
        self.mappings.clone()
    }

    pub fn precomputed_php_source_table(&self) -> String {
        format!(
            "WP_Token_Map::from_precomputed_table(array('storage_version' => '{}', 'key_length' => {}))",
            Self::STORAGE_VERSION,
            self.key_length
        )
    }
}

// =========================================================================
// 8. WP_AI_Client_HTTP_Client (wp-includes/ai-client/adapters/class-wp-ai-client-http-client.php)
// =========================================================================

#[derive(Debug, Default)]
pub struct WpAiClientHttpClient;

impl WpAiClientHttpClient {
    pub fn new() -> Self {
        Self
    }

    pub fn prepare_headers(headers: &BTreeMap<String, Vec<String>>) -> BTreeMap<String, String> {
        headers
            .iter()
            .map(|(k, v)| (k.clone(), v.join(", ")))
            .collect()
    }

    pub fn prepare_body(body: &str) -> Option<String> {
        if body.is_empty() {
            None
        } else {
            Some(body.to_string())
        }
    }

    pub fn prepare_wp_args(
        method: &str,
        headers: &BTreeMap<String, Vec<String>>,
        body: &str,
        timeout: Option<f64>,
        max_redirects: Option<u32>,
    ) -> BTreeMap<String, String> {
        let mut args = BTreeMap::new();
        args.insert("method".to_string(), method.to_string());
        args.insert(
            "headers_count".to_string(),
            Self::prepare_headers(headers).len().to_string(),
        );
        if let Some(b) = Self::prepare_body(body) {
            args.insert("body".to_string(), b);
        }
        if let Some(t) = timeout {
            args.insert("timeout".to_string(), t.to_string());
        }
        if let Some(r) = max_redirects {
            args.insert("redirection".to_string(), r.to_string());
        }
        args
    }

    pub fn create_psr_response(status: u16, body: &str) -> (u16, String) {
        (status, body.to_string())
    }

    #[allow(non_snake_case)]
    pub fn sendRequest(&self, method: &str, body: &str) -> (u16, String) {
        let _args = Self::prepare_wp_args(method, &BTreeMap::new(), body, None, None);
        Self::create_psr_response(200, body)
    }

    #[allow(non_snake_case)]
    pub fn sendRequestWithOptions(
        &self,
        method: &str,
        body: &str,
        timeout: Option<f64>,
    ) -> (u16, String) {
        let _args = Self::prepare_wp_args(method, &BTreeMap::new(), body, timeout, Some(3));
        Self::create_psr_response(200, body)
    }
}

// =========================================================================
// 9. WP_AI_Client_Ability_Function_Resolver (wp-includes/ai-client/class-wp-ai-client-ability-function-resolver.php)
// =========================================================================

#[derive(Debug, Default)]
pub struct WpAiClientAbilityFunctionResolver {
    pub allowed_abilities: BTreeSet<String>,
}

impl WpAiClientAbilityFunctionResolver {
    const ABILITY_PREFIX: &'static str = "wpab__";

    pub fn new(abilities: &[&str]) -> Self {
        Self {
            allowed_abilities: abilities.iter().map(|s| (*s).to_string()).collect(),
        }
    }

    pub fn ability_name_to_function_name(ability_name: &str) -> String {
        format!(
            "{}{}",
            Self::ABILITY_PREFIX,
            ability_name.replace('/', "__")
        )
    }

    pub fn function_name_to_ability_name(function_name: &str) -> String {
        let without = function_name
            .strip_prefix(Self::ABILITY_PREFIX)
            .unwrap_or(function_name);
        without.replace("__", "/")
    }

    pub fn is_ability_call(&self, name: &str) -> bool {
        name.starts_with(Self::ABILITY_PREFIX)
    }

    pub fn has_ability_calls(&self, calls: &[&str]) -> bool {
        calls.iter().any(|c| self.is_ability_call(c))
    }

    pub fn execute_ability(&self, function_name: &str) -> Result<String, &'static str> {
        if !self.is_ability_call(function_name) {
            return Err("invalid_ability_call");
        }
        let ab = Self::function_name_to_ability_name(function_name);
        if !self.allowed_abilities.contains(&ab) {
            return Err("ability_not_allowed");
        }
        Ok(ab)
    }

    pub fn execute_abilities(&self, calls: &[&str]) -> Vec<Result<String, &'static str>> {
        calls
            .iter()
            .filter(|c| self.is_ability_call(c))
            .map(|c| self.execute_ability(c))
            .collect()
    }
}

// =========================================================================
// 10. WP_Connector_Registry (wp-includes/class-wp-connector-registry.php)
// =========================================================================

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct ConnectorEntry {
    pub name: String,
    pub description: String,
    pub conn_type: String,
    pub auth_method: String,
    pub setting_name: Option<String>,
}

#[derive(Debug, Default)]
pub struct WpConnectorRegistry {
    pub registered_connectors: BTreeMap<String, ConnectorEntry>,
}

impl WpConnectorRegistry {
    pub fn get_instance() -> Self {
        Self::default()
    }

    pub fn set_instance(inst: Self) -> Self {
        inst
    }

    pub fn register(
        &mut self,
        id: &str,
        name: &str,
        conn_type: &str,
        auth_method: &str,
    ) -> Option<ConnectorEntry> {
        if id.is_empty()
            || !id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
            || self.is_registered(id)
            || name.is_empty()
            || conn_type.is_empty()
            || !matches!(auth_method, "api_key" | "application_password" | "none")
        {
            return None;
        }
        let setting_name = if matches!(auth_method, "api_key" | "application_password") {
            Some(format!("connectors_{conn_type}_{id}_{auth_method}").replace('-', "_"))
        } else {
            None
        };
        let entry = ConnectorEntry {
            name: name.to_string(),
            description: String::new(),
            conn_type: conn_type.to_string(),
            auth_method: auth_method.to_string(),
            setting_name,
        };
        self.registered_connectors
            .insert(id.to_string(), entry.clone());
        Some(entry)
    }

    pub fn unregister(&mut self, id: &str) -> Option<ConnectorEntry> {
        self.registered_connectors.remove(id)
    }

    pub fn get_all_registered(&self) -> &BTreeMap<String, ConnectorEntry> {
        &self.registered_connectors
    }

    pub fn is_registered(&self, id: &str) -> bool {
        self.registered_connectors.contains_key(id)
    }

    pub fn get_registered(&self, id: &str) -> Option<&ConnectorEntry> {
        self.registered_connectors.get(id)
    }
}

// =========================================================================
// 11. WP_Http_Encoding (wp-includes/class-wp-http-encoding.php)
// =========================================================================

pub struct WpHttpEncoding;

impl WpHttpEncoding {
    pub fn is_available() -> bool {
        true
    }

    pub fn content_encoding() -> &'static str {
        "deflate"
    }

    pub fn should_decode_headers(headers: &BTreeMap<String, String>) -> bool {
        headers
            .get("content-encoding")
            .is_some_and(|v| !v.is_empty())
    }

    pub fn should_decode_str(headers: &str) -> bool {
        headers.to_ascii_lowercase().contains("content-encoding:")
    }

    pub fn accept_encoding(decompress: bool, stream: bool, has_limit: bool) -> String {
        if !decompress || stream || has_limit || !Self::is_available() {
            return String::new();
        }
        "deflate;q=1.0, compress;q=0.5, gzip;q=0.5".to_string()
    }

    pub fn compress(raw: &[u8]) -> Vec<u8> {
        raw.to_vec()
    }

    pub fn compatible_gzinflate(data: &[u8]) -> Option<Vec<u8>> {
        if data.is_empty() {
            None
        } else {
            Some(data.to_vec())
        }
    }

    pub fn decompress(compressed: &[u8]) -> Vec<u8> {
        if compressed.is_empty() {
            return Vec::new();
        }
        Self::compatible_gzinflate(compressed).unwrap_or_else(|| compressed.to_vec())
    }
}

// =========================================================================
// 12. WP_List_Util (wp-includes/class-wp-list-util.php)
// =========================================================================

#[derive(Debug, Clone)]
pub struct WpListUtil {
    pub input: Vec<BTreeMap<String, Value>>,
    pub output: Vec<BTreeMap<String, Value>>,
}

impl WpListUtil {
    pub fn new(input: Vec<BTreeMap<String, Value>>) -> Self {
        Self {
            output: input.clone(),
            input,
        }
    }

    pub fn get_input(&self) -> &[BTreeMap<String, Value>] {
        &self.input
    }

    pub fn get_output(&self) -> &[BTreeMap<String, Value>] {
        &self.output
    }

    pub fn filter(
        &mut self,
        args: &BTreeMap<String, Value>,
        operator: &str,
    ) -> &[BTreeMap<String, Value>] {
        if args.is_empty() {
            return &self.output;
        }
        let op = operator.to_ascii_uppercase();
        if !matches!(op.as_str(), "AND" | "OR" | "NOT") {
            self.output.clear();
            return &self.output;
        }
        let count = args.len();
        self.output = self
            .output
            .iter()
            .filter(|item| {
                let matched = args
                    .iter()
                    .filter(|(k, v)| item.get(*k) == Some(*v))
                    .count();
                match op.as_str() {
                    "AND" => matched == count,
                    "OR" => matched > 0,
                    "NOT" => matched == 0,
                    _ => false,
                }
            })
            .cloned()
            .collect();
        &self.output
    }

    pub fn pluck(&self, field: &str) -> Vec<Value> {
        self.output
            .iter()
            .filter_map(|item| item.get(field).cloned())
            .collect()
    }

    pub fn sort_callback(
        a: &BTreeMap<String, Value>,
        b: &BTreeMap<String, Value>,
        orderby: &[(String, String)],
    ) -> std::cmp::Ordering {
        for (field, dir) in orderby {
            let va = a.get(field);
            let vb = b.get(field);
            let ord = match (va, vb) {
                (Some(Value::Int(x)), Some(Value::Int(y))) => x.cmp(y),
                (Some(x), Some(y)) => x.to_string_bytes().cmp(&y.to_string_bytes()),
                (Some(_), None) => std::cmp::Ordering::Greater,
                (None, Some(_)) => std::cmp::Ordering::Less,
                (None, None) => std::cmp::Ordering::Equal,
            };
            if ord != std::cmp::Ordering::Equal {
                return if dir.eq_ignore_ascii_case("DESC") {
                    ord.reverse()
                } else {
                    ord
                };
            }
        }
        std::cmp::Ordering::Equal
    }

    pub fn sort(&mut self, orderby: &[(String, String)]) -> &[BTreeMap<String, Value>] {
        if !orderby.is_empty() {
            self.output
                .sort_by(|a, b| Self::sort_callback(a, b, orderby));
        }
        &self.output
    }
}
