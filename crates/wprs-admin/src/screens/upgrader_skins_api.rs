//! Ports of 6 Upgrader Skin classes (34 methods):
//! - `WP_Upgrader_Skin` (15 methods)
//! - `Automatic_Upgrader_Skin` (5 methods)
//! - `WP_Ajax_Upgrader_Skin` (5 methods)
//! - `Plugin_Upgrader_Skin` (2 methods)
//! - `Theme_Upgrader_Skin` (2 methods)
//! - `Language_Pack_Upgrader_Skin` (5 methods)

use std::collections::BTreeMap;

use wprs_formatting::escaping::{EscapeContext, esc_attr, esc_html};
use wprs_formatting::url::{UrlContext, esc_url};
use wprs_hooks::HookContext;
use wprs_php::{Key, PhpArray, Value};

use crate::admin::plugin_api::php_push;

pub(crate) fn php_string(v: &Value) -> String {
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}

pub(crate) fn esc_attr_str<C: EscapeContext>(ctx: &mut C, s: &str) -> String {
    esc_attr(ctx, s.as_bytes())
        .map(|b| php_string(&b))
        .unwrap_or_else(|_| s.to_owned())
}

pub(crate) fn esc_html_str<C: EscapeContext>(ctx: &mut C, s: &str) -> String {
    esc_html(ctx, s.as_bytes())
        .map(|b| php_string(&b))
        .unwrap_or_else(|_| s.to_owned())
}

pub(crate) fn esc_url_str<C: UrlContext + HookContext>(ctx: &mut C, s: &str) -> String {
    esc_url(
        ctx,
        Value::String(s.as_bytes().to_vec()),
        Value::Null,
        Value::String(b"display".to_vec()),
    )
    .map(|b| php_string(&b))
    .unwrap_or_else(|_| s.to_owned())
}

pub(crate) fn strip_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for ch in s.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}

pub(crate) fn urlencode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.') {
            out.push(b as char);
        } else if b == b' ' {
            out.push('+');
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Minimal `vsprintf` supporting `%s`, `%d`, `%N$s`, `%N$d`, and `%%`.
pub(crate) fn wp_vsprintf(fmt: &str, args: &[String]) -> String {
    let bytes = fmt.as_bytes();
    let mut out = String::with_capacity(fmt.len() + 16);
    let mut i = 0;
    let mut seq = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 1 < bytes.len() {
            if bytes[i + 1] == b'%' {
                out.push('%');
                i += 2;
                continue;
            }
            if matches!(bytes[i + 1], b's' | b'd') {
                if let Some(a) = args.get(seq) {
                    if bytes[i + 1] == b'd' {
                        let n: i64 = a.trim().parse().unwrap_or(0);
                        out.push_str(&n.to_string());
                    } else {
                        out.push_str(a);
                    }
                }
                seq += 1;
                i += 2;
                continue;
            }
            // Positional %N$s or %N$d
            let mut j = i + 1;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if j > i + 1
                && j + 1 < bytes.len()
                && bytes[j] == b'$'
                && matches!(bytes[j + 1], b's' | b'd')
            {
                if let Ok(pos) = fmt[i + 1..j].parse::<usize>()
                    && pos >= 1
                    && let Some(a) = args.get(pos - 1)
                {
                    if bytes[j + 1] == b'd' {
                        let n: i64 = a.trim().parse().unwrap_or(0);
                        out.push_str(&n.to_string());
                    } else {
                        out.push_str(a);
                    }
                }
                i = j + 2;
                continue;
            }
        }
        let ch = fmt[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Basic HTML filter matching `Automatic_Upgrader_Skin::feedback`'s `wp_kses` allowlist
/// (`a[href]`, `br`, `em`, `strong`).
fn kses_basic_upgrade_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    let bytes = input.as_bytes();
    while i < bytes.len() {
        if bytes[i] == b'<'
            && let Some(rel_end) = input[i..].find('>')
        {
            let tag = &input[i..=i + rel_end];
            let inner = tag[1..tag.len() - 1].trim();
            let is_close = inner.starts_with('/');
            let name_part = if is_close { inner[1..].trim() } else { inner };
            let tag_name = name_part
                .split(|c: char| c.is_ascii_whitespace() || c == '/')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            match tag_name.as_str() {
                "em" | "strong" | "br" | "a" => {
                    out.push_str(tag);
                }
                _ => {}
            }
            i += rel_end + 1;
            continue;
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Minimal WP_Error representation for upgrader skins.
#[derive(Debug, Clone, Default)]
pub(crate) struct SkinWpError {
    pub errors: Vec<(String, String, Option<String>)>,
}

impl SkinWpError {
    pub(crate) fn add(&mut self, code: &str, message: &str, data: Option<String>) {
        self.errors
            .push((code.to_owned(), message.to_owned(), data));
    }

    pub(crate) fn has_errors(&self) -> bool {
        !self.errors.is_empty()
    }

    pub(crate) fn get_error_codes(&self) -> Vec<String> {
        let mut codes = Vec::new();
        for (c, _, _) in &self.errors {
            if !codes.contains(c) {
                codes.push(c.clone());
            }
        }
        codes
    }

    pub(crate) fn get_error_message(&self, code: &str) -> String {
        self.errors
            .iter()
            .find(|(c, _, _)| c == code)
            .map(|(_, m, _)| m.clone())
            .unwrap_or_default()
    }

    pub(crate) fn get_error_data(&self, code: &str) -> Option<&str> {
        self.errors
            .iter()
            .rev()
            .find(|(c, _, _)| c == code)
            .and_then(|(_, _, d)| d.as_deref())
    }

    pub(crate) fn first_error_code(&self) -> String {
        self.errors
            .first()
            .map(|(c, _, _)| c.clone())
            .unwrap_or_default()
    }

    pub(crate) fn first_error_data(&self) -> Option<&str> {
        let first_code = self.errors.first().map(|(c, _, _)| c.as_str())?;
        self.get_error_data(first_code)
    }
}

/// Result of an upgrade operation.
#[derive(Debug, Clone, Default)]
pub(crate) enum SkinResult {
    #[default]
    False,
    Bool(bool),
    String(String),
    Error(SkinWpError),
}

impl SkinResult {
    pub(crate) fn as_error(&self) -> Option<&SkinWpError> {
        match self {
            Self::Error(e) => Some(e),
            _ => None,
        }
    }
    pub(crate) fn is_truthy(&self) -> bool {
        match self {
            Self::False => false,
            Self::Bool(b) => *b,
            Self::String(s) => !s.is_empty() && s != "0",
            Self::Error(_) => true,
        }
    }

    pub(crate) fn is_error(&self) -> bool {
        matches!(self, Self::Error(_))
    }

    pub(crate) fn is_up_to_date(&self) -> bool {
        matches!(self, Self::String(s) if s == "up_to_date")
    }
}

/// Feedback/error input that can be a string or a WP_Error.
#[derive(Debug, Clone)]
pub(crate) enum SkinMessage {
    Text(String),
    Error(SkinWpError),
    Array,
}

// ---------------------------------------------------------------------------
// 1. WP_Upgrader_Skin (15 methods)
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
pub(crate) struct WpUpgraderSkin {
    pub options: BTreeMap<String, Value>,
    pub upgrader_strings: BTreeMap<String, String>,
    pub done_header: bool,
    pub done_footer: bool,
    pub result: SkinResult,
}

impl WpUpgraderSkin {
    /// Port of `WP_Upgrader_Skin::__construct`.
    pub(crate) fn construct(args: &PhpArray) -> Self {
        let mut opts = BTreeMap::new();
        opts.insert("url".to_owned(), Value::String(Vec::new()));
        opts.insert("nonce".to_owned(), Value::String(Vec::new()));
        opts.insert("title".to_owned(), Value::String(Vec::new()));
        opts.insert("context".to_owned(), Value::Bool(false));
        for (k, v) in args.iter() {
            let ks = match k {
                Key::String(b) => String::from_utf8_lossy(b).into_owned(),
                Key::Int(n) => n.to_string(),
            };
            opts.insert(ks, v.clone());
        }
        Self {
            options: opts,
            ..Self::default()
        }
    }

    pub(crate) fn opt_str(&self, key: &str) -> String {
        self.options.get(key).map(php_string).unwrap_or_default()
    }

    /// Port of `WP_Upgrader_Skin::set_upgrader`.
    pub(crate) fn set_upgrader(&mut self, strings: BTreeMap<String, String>) {
        self.upgrader_strings = strings;
        self.add_strings();
    }

    /// Port of `WP_Upgrader_Skin::add_strings`.
    pub(crate) fn add_strings(&mut self) {}

    /// Port of `WP_Upgrader_Skin::set_result`.
    pub(crate) fn set_result(&mut self, result: SkinResult) {
        self.result = result;
    }

    /// Port of `WP_Upgrader_Skin::request_filesystem_credentials`.
    pub(crate) fn request_filesystem_credentials(&self, fs_available: bool) -> bool {
        fs_available
    }

    /// Port of `WP_Upgrader_Skin::header`.
    pub(crate) fn header(&mut self) -> String {
        if self.done_header {
            return String::new();
        }
        self.done_header = true;
        format!("<div class=\"wrap\"><h1>{}</h1>", self.opt_str("title"))
    }

    /// Port of `WP_Upgrader_Skin::footer`.
    pub(crate) fn footer(&mut self) -> String {
        if self.done_footer {
            return String::new();
        }
        self.done_footer = true;
        "</div>".to_owned()
    }

    /// Port of `WP_Upgrader_Skin::feedback`.
    pub(crate) fn feedback<C: EscapeContext>(
        &self,
        ctx: &mut C,
        feedback: &str,
        args: &[String],
    ) -> String {
        let mut msg = self
            .upgrader_strings
            .get(feedback)
            .cloned()
            .unwrap_or_else(|| feedback.to_owned());

        if msg.contains('%') && !args.is_empty() {
            let clean_args: Vec<String> = args
                .iter()
                .map(|a| esc_html_str(ctx, &strip_tags(a)))
                .collect();
            msg = wp_vsprintf(&msg, &clean_args);
        }
        if msg.is_empty() {
            return String::new();
        }
        format!("<p>{msg}</p>\n")
    }

    /// Port of `WP_Upgrader_Skin::error`.
    pub(crate) fn error<C: EscapeContext>(&mut self, ctx: &mut C, errors: &SkinMessage) -> String {
        let mut out = String::new();
        if !self.done_header {
            out.push_str(&self.header());
        }
        match errors {
            SkinMessage::Text(s) => out.push_str(&self.feedback(ctx, s, &[])),
            SkinMessage::Error(err) if err.has_errors() => {
                let first_data = err.first_error_data().map(str::to_owned);
                for (_, msg, _) in &err.errors {
                    if let Some(d) = &first_data
                        && !d.is_empty()
                    {
                        let escaped = esc_html_str(ctx, &strip_tags(d));
                        out.push_str(&self.feedback(ctx, &format!("{msg} {escaped}"), &[]));
                    } else {
                        out.push_str(&self.feedback(ctx, msg, &[]));
                    }
                }
            }
            _ => {}
        }
        out
    }

    /// Port of `WP_Upgrader_Skin::before`.
    pub(crate) fn before(&self) -> String {
        String::new()
    }

    /// Port of `WP_Upgrader_Skin::after`.
    pub(crate) fn after(&self) -> String {
        String::new()
    }

    /// Port of `WP_Upgrader_Skin::decrement_update_count`.
    pub(crate) fn decrement_update_count(&self, update_type: &str, iframe_request: bool) -> String {
        if !self.result.is_truthy() || self.result.is_error() || self.result.is_up_to_date() {
            return String::new();
        }
        if iframe_request {
            format!(
                "<script>\n\t\t\t\t\tif ( window.postMessage && JSON ) {{\n\t\t\t\t\t\twindow.parent.postMessage(\n\t\t\t\t\t\t\tJSON.stringify( {{\n\t\t\t\t\t\t\t\taction: \"decrementUpdateCount\",\n\t\t\t\t\t\t\t\tupgradeType: \"{update_type}\"\n\t\t\t\t\t\t\t}} ),\n\t\t\t\t\t\t\twindow.location.protocol + \"//\" + window.location.hostname\n\t\t\t\t\t\t\t\t+ ( \"\" !== window.location.port ? \":\" + window.location.port : \"\" )\n\t\t\t\t\t\t);\n\t\t\t\t\t}}\n\t\t\t\t</script>"
            )
        } else {
            format!(
                "<script>\n\t\t\t\t\t(function( wp ) {{\n\t\t\t\t\t\tif ( wp && wp.updates && wp.updates.decrementCount ) {{\n\t\t\t\t\t\t\twp.updates.decrementCount( \"{update_type}\" );\n\t\t\t\t\t\t}}\n\t\t\t\t\t}})( window.wp );\n\t\t\t\t</script>"
            )
        }
    }

    /// Port of `WP_Upgrader_Skin::bulk_header`.
    pub(crate) fn bulk_header(&self) -> String {
        String::new()
    }

    /// Port of `WP_Upgrader_Skin::bulk_footer`.
    pub(crate) fn bulk_footer(&self) -> String {
        String::new()
    }

    /// Port of `WP_Upgrader_Skin::hide_process_failed`.
    pub(crate) fn hide_process_failed(&self, _err: &SkinWpError) -> bool {
        false
    }
}

// ---------------------------------------------------------------------------
// 2. Automatic_Upgrader_Skin (5 methods)
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
pub(crate) struct AutomaticUpgraderSkin {
    pub base: WpUpgraderSkin,
    pub messages: Vec<String>,
    pub buffer: Option<String>,
}

impl AutomaticUpgraderSkin {
    /// Port of `Automatic_Upgrader_Skin::request_filesystem_credentials`.
    pub(crate) fn request_filesystem_credentials(
        &mut self,
        context: &str,
        fs_available: bool,
    ) -> bool {
        if !context.is_empty() {
            self.base.options.insert(
                "context".to_owned(),
                Value::String(context.as_bytes().to_vec()),
            );
        }
        self.base.request_filesystem_credentials(fs_available)
    }

    /// Port of `Automatic_Upgrader_Skin::get_upgrade_messages`.
    pub(crate) fn get_upgrade_messages(&self) -> PhpArray {
        let mut out = PhpArray::new();
        for m in &self.messages {
            php_push(&mut out, Value::String(m.as_bytes().to_vec()));
        }
        out
    }

    /// Port of `Automatic_Upgrader_Skin::feedback`.
    pub(crate) fn feedback(&mut self, feedback: &SkinMessage, args: &[String]) {
        let mut string = match feedback {
            SkinMessage::Error(e) => e
                .errors
                .first()
                .map(|(_, m, _)| m.clone())
                .unwrap_or_default(),
            SkinMessage::Array => return,
            SkinMessage::Text(s) => s.clone(),
        };

        if let Some(mapped) = self.base.upgrader_strings.get(&string)
            && !mapped.is_empty()
        {
            string = mapped.clone();
        }

        if string.contains('%') && !args.is_empty() {
            string = wp_vsprintf(&string, args);
        }

        string = kses_basic_upgrade_html(string.trim());
        if string.is_empty() {
            return;
        }
        self.messages.push(string);
    }

    /// Port of `Automatic_Upgrader_Skin::header`.
    pub(crate) fn header(&mut self) {
        self.buffer = Some(String::new());
    }

    /// Port of `Automatic_Upgrader_Skin::footer`.
    pub(crate) fn footer(&mut self, buffered_output: &str) {
        let mut content = self.buffer.take().unwrap_or_default();
        content.push_str(buffered_output);
        if !content.is_empty() {
            self.feedback(&SkinMessage::Text(content), &[]);
        }
    }
}

// ---------------------------------------------------------------------------
// 3. WP_Ajax_Upgrader_Skin (5 methods)
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
pub(crate) struct WpAjaxUpgraderSkin {
    pub auto: AutomaticUpgraderSkin,
    pub errors: SkinWpError,
}

impl WpAjaxUpgraderSkin {
    /// Port of `WP_Ajax_Upgrader_Skin::__construct`.
    pub(crate) fn construct(args: &PhpArray) -> Self {
        Self {
            auto: AutomaticUpgraderSkin {
                base: WpUpgraderSkin::construct(args),
                ..AutomaticUpgraderSkin::default()
            },
            errors: SkinWpError::default(),
        }
    }

    /// Port of `WP_Ajax_Upgrader_Skin::get_errors`.
    pub(crate) fn get_errors(&self) -> &SkinWpError {
        &self.errors
    }

    /// Port of `WP_Ajax_Upgrader_Skin::get_error_messages`.
    pub(crate) fn get_error_messages<C: EscapeContext>(&self, ctx: &mut C) -> String {
        let mut messages = Vec::new();
        for code in self.errors.get_error_codes() {
            let msg = self.errors.get_error_message(&code);
            if let Some(data) = self.errors.get_error_data(&code)
                && !data.is_empty()
            {
                let escaped = esc_html_str(ctx, &strip_tags(data));
                messages.push(format!("{msg} {escaped}"));
            } else {
                messages.push(msg);
            }
        }
        messages.join(", ")
    }

    /// Port of `WP_Ajax_Upgrader_Skin::error`.
    pub(crate) fn error(&mut self, errors: &SkinMessage, args: &[String]) {
        match errors {
            SkinMessage::Text(s) => {
                let mut string = s.clone();
                if let Some(mapped) = self.auto.base.upgrader_strings.get(&string)
                    && !mapped.is_empty()
                {
                    string = mapped.clone();
                }
                if string.contains('%') && !args.is_empty() {
                    string = wp_vsprintf(&string, args);
                }
                let count = self.errors.get_error_codes().len();
                self.errors.add(
                    &format!("unknown_upgrade_error_{}", count + 1),
                    &string,
                    None,
                );
            }
            SkinMessage::Error(err) => {
                for code in err.get_error_codes() {
                    self.errors.add(
                        &code,
                        &err.get_error_message(&code),
                        err.get_error_data(&code).map(str::to_owned),
                    );
                }
            }
            SkinMessage::Array => {}
        }
        // parent::error() calls feedback() on Automatic_Upgrader_Skin.
        match errors {
            SkinMessage::Text(s) => self.auto.feedback(&SkinMessage::Text(s.clone()), args),
            SkinMessage::Error(err) if err.has_errors() => {
                let first_data = err.first_error_data().map(str::to_owned);
                for (_, msg, _) in &err.errors {
                    if let Some(d) = &first_data
                        && !d.is_empty()
                    {
                        self.auto
                            .feedback(&SkinMessage::Text(format!("{msg} {}", strip_tags(d))), &[]);
                    } else {
                        self.auto.feedback(&SkinMessage::Text(msg.clone()), &[]);
                    }
                }
            }
            _ => {}
        }
    }

    /// Port of `WP_Ajax_Upgrader_Skin::feedback`.
    pub(crate) fn feedback(&mut self, feedback: &SkinMessage, args: &[String]) {
        if let SkinMessage::Error(err) = feedback {
            for code in err.get_error_codes() {
                self.errors.add(
                    &code,
                    &err.get_error_message(&code),
                    err.get_error_data(&code).map(str::to_owned),
                );
            }
        }
        self.auto.feedback(feedback, args);
    }
}

// ---------------------------------------------------------------------------
// 4. Plugin_Upgrader_Skin (2 methods)
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
pub(crate) struct PluginUpgraderSkin {
    pub base: WpUpgraderSkin,
    pub plugin: String,
    pub plugin_active: bool,
    pub plugin_network_active: bool,
}

impl PluginUpgraderSkin {
    /// Port of `Plugin_Upgrader_Skin::__construct`.
    pub(crate) fn construct(
        args: &PhpArray,
        plugin_active: bool,
        plugin_network_active: bool,
    ) -> Self {
        let mut merged = PhpArray::new();
        for (k, v) in [
            ("url", ""),
            ("plugin", ""),
            ("nonce", ""),
            ("title", "Update Plugin"),
        ] {
            merged.insert(
                Key::String(k.as_bytes().to_vec()),
                Value::String(v.as_bytes().to_vec()),
            );
        }
        for (k, v) in args.iter() {
            merged.insert(k.clone(), v.clone());
        }
        let plugin = merged
            .get(&Key::String(b"plugin".to_vec()))
            .map(php_string)
            .unwrap_or_default();
        Self {
            base: WpUpgraderSkin::construct(&merged),
            plugin,
            plugin_active,
            plugin_network_active,
        }
    }

    /// Port of `Plugin_Upgrader_Skin::after`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn after<C: EscapeContext>(
        &mut self,
        ctx: &mut C,
        plugin_info: &str,
        self_admin_url_base: &str,
        can_activate: bool,
        nonce_token: &str,
    ) -> String {
        self.plugin = plugin_info.to_owned();
        let mut out = String::new();
        if !self.plugin.is_empty() && !self.base.result.is_error() && self.plugin_active {
            let nw = if self.plugin_network_active { "1" } else { "" };
            let src = format!(
                "update.php?action=activate-plugin&networkwide={nw}&plugin={}&amp;_wpnonce={nonce_token}",
                urlencode(&self.plugin)
            );
            out.push_str(&format!(
                "<iframe title=\"{}\" style=\"border:0;overflow:hidden\" width=\"100%\" height=\"170\" src=\"{src}\"></iframe>",
                esc_attr_str(ctx, "Update progress")
            ));
        }

        out.push_str(&self.base.decrement_update_count("plugin", false));

        let mut actions = Vec::new();
        if !self.plugin_active
            && self.base.result.is_truthy()
            && !self.base.result.is_error()
            && can_activate
        {
            actions.push(format!(
                "<a href=\"plugins.php?action=activate&amp;plugin={}&amp;_wpnonce={nonce_token}\" target=\"_parent\">Activate Plugin</a>",
                urlencode(&self.plugin)
            ));
        }
        actions.push(format!(
            "<a href=\"{self_admin_url_base}plugins.php\" target=\"_parent\">Go to Plugins page</a>"
        ));

        if !actions.is_empty() {
            out.push_str(&self.base.feedback(ctx, &actions.join(" | "), &[]));
        }
        out
    }
}

// ---------------------------------------------------------------------------
// 5. Theme_Upgrader_Skin (2 methods)
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
pub(crate) struct ThemeUpgraderSkin {
    pub base: WpUpgraderSkin,
    #[allow(dead_code)]
    pub theme: String,
}

impl ThemeUpgraderSkin {
    /// Port of `Theme_Upgrader_Skin::__construct`.
    pub(crate) fn construct(args: &PhpArray) -> Self {
        let mut merged = PhpArray::new();
        for (k, v) in [
            ("url", ""),
            ("theme", ""),
            ("nonce", ""),
            ("title", "Update Theme"),
        ] {
            merged.insert(
                Key::String(k.as_bytes().to_vec()),
                Value::String(v.as_bytes().to_vec()),
            );
        }
        for (k, v) in args.iter() {
            merged.insert(k.clone(), v.clone());
        }
        let theme = merged
            .get(&Key::String(b"theme".to_vec()))
            .map(php_string)
            .unwrap_or_default();
        Self {
            base: WpUpgraderSkin::construct(&merged),
            theme,
        }
    }

    /// Port of `Theme_Upgrader_Skin::after`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn after<C: EscapeContext + UrlContext + HookContext>(
        &self,
        ctx: &mut C,
        theme_name: Option<&str>,
        stylesheet: &str,
        template: &str,
        active_stylesheet: &str,
        admin_url_base: &str,
        can_switch: bool,
        can_customize: bool,
        is_network_admin: bool,
        nonce_token: &str,
    ) -> String {
        let mut out = self.base.decrement_update_count("theme", false);
        let mut actions = Vec::new();

        if let Some(name) = theme_name {
            let show_theme_actions =
                self.base.result.is_truthy() && !self.base.result.is_error() && !is_network_admin;
            if show_theme_actions {
                let customize_url = format!(
                    "{admin_url_base}customize.php?theme={}&return={}",
                    urlencode(stylesheet),
                    urlencode(&format!("{admin_url_base}themes.php"))
                );
                let activate_link = format!(
                    "{admin_url_base}themes.php?action=activate&template={}&stylesheet={}&_wpnonce={nonce_token}",
                    urlencode(template),
                    urlencode(stylesheet)
                );
                if active_stylesheet == stylesheet {
                    if can_customize {
                        actions.push(format!(
                            "<a href=\"{}\" class=\"hide-if-no-customize load-customize\"><span aria-hidden=\"true\">Customize</span><span class=\"screen-reader-text\">Customize &#8220;{name}&#8221;</span></a>",
                            esc_url_str(ctx, &customize_url)
                        ));
                    }
                } else if can_switch {
                    if can_customize {
                        actions.push(format!(
                            "<a href=\"{}\" class=\"hide-if-no-customize load-customize\"><span aria-hidden=\"true\">Live Preview</span><span class=\"screen-reader-text\">Live Preview &#8220;{name}&#8221;</span></a>",
                            esc_url_str(ctx, &customize_url)
                        ));
                    }
                    actions.push(format!(
                        "<a href=\"{}\" class=\"activatelink\"><span aria-hidden=\"true\">Activate</span><span class=\"screen-reader-text\">Activate &#8220;{name}&#8221;</span></a>",
                        esc_url_str(ctx, &activate_link)
                    ));
                }
            }
        }

        actions.push(format!(
            "<a href=\"{admin_url_base}themes.php\" target=\"_parent\">Go to Themes page</a>"
        ));
        if !actions.is_empty() {
            out.push_str(&self.base.feedback(ctx, &actions.join(" | "), &[]));
        }
        out
    }
}

// ---------------------------------------------------------------------------
// 6. Language_Pack_Upgrader_Skin (5 methods)
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
pub(crate) struct LanguagePackUpgraderSkin {
    pub base: WpUpgraderSkin,
    pub display_footer_actions: bool,
}

impl LanguagePackUpgraderSkin {
    /// Port of `Language_Pack_Upgrader_Skin::__construct`.
    pub(crate) fn construct(args: &PhpArray) -> Self {
        let mut merged = PhpArray::new();
        for (k, v) in [
            ("url", Value::String(Vec::new())),
            ("nonce", Value::String(Vec::new())),
            ("title", Value::String(b"Update Translations".to_vec())),
            ("skip_header_footer", Value::Bool(false)),
        ] {
            merged.insert(Key::String(k.as_bytes().to_vec()), v);
        }
        for (k, v) in args.iter() {
            merged.insert(k.clone(), v.clone());
        }
        let skip = merged
            .get(&Key::String(b"skip_header_footer".to_vec()))
            .is_some_and(Value::to_bool);
        let mut base = WpUpgraderSkin::construct(&merged);
        let mut display_footer_actions = true;
        if skip {
            base.done_header = true;
            base.done_footer = true;
            display_footer_actions = false;
        }
        Self {
            base,
            display_footer_actions,
        }
    }

    /// Port of `Language_Pack_Upgrader_Skin::before`.
    pub(crate) fn before(&self, name: &str, language: &str) -> String {
        format!(
            "<div class=\"update-messages lp-show-latest\"><h2>Updating translations for {name} ({language})&#8230;</h2>"
        )
    }

    /// Port of `Language_Pack_Upgrader_Skin::error`.
    pub(crate) fn error<C: EscapeContext>(&mut self, ctx: &mut C, errors: &SkinMessage) -> String {
        let inner = self.base.error(ctx, errors);
        format!("<div class=\"lp-error\">{inner}</div>")
    }

    /// Port of `Language_Pack_Upgrader_Skin::after`.
    pub(crate) fn after(&self) -> String {
        "</div>".to_owned()
    }

    /// Port of `Language_Pack_Upgrader_Skin::bulk_footer`.
    pub(crate) fn bulk_footer<C: EscapeContext>(
        &self,
        ctx: &mut C,
        self_admin_url_base: &str,
    ) -> String {
        let mut out = self.base.decrement_update_count("translation", false);
        if self.display_footer_actions {
            let link = format!(
                "<a href=\"{self_admin_url_base}update-core.php\" target=\"_parent\">Go to WordPress Updates page</a>"
            );
            out.push_str(&self.base.feedback(ctx, &link, &[]));
        }
        out
    }
}
