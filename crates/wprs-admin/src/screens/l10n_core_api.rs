//! Port of wp-includes/l10n.php (48 functions + 20 hooks = 68 symbols).

use std::collections::{BTreeMap, BTreeSet};

use wprs_hooks::{HookContext, apply_filters, do_action};
use wprs_php::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoopedPlural {
    pub singular: String,
    pub plural: String,
    pub context: Option<String>,
    pub domain: Option<String>,
}

#[derive(Debug, Default)]
pub struct L10nState {
    pub locale: String,
    pub locale_stack: Vec<String>,
    pub loaded_domains: BTreeSet<String>,
    pub translations: BTreeMap<String, BTreeMap<String, String>>,
    pub available_languages: Vec<String>,
    pub rtl: bool,
}

impl L10nState {
    pub fn new() -> Self {
        Self {
            locale: "en_US".to_string(),
            ..Default::default()
        }
    }

    pub fn get_locale<C: HookContext>(&self, ctx: &mut C) -> String {
        let loc = if self.locale.is_empty() {
            "en_US".to_string()
        } else {
            self.locale.clone()
        };
        let filtered = apply_filters(ctx, "locale", Value::String(loc.into_bytes()), &[]);
        String::from_utf8_lossy(&filtered.to_string_bytes()).into_owned()
    }

    pub fn determine_locale<C: HookContext>(&self, ctx: &mut C) -> String {
        let _ = apply_filters(ctx, "pre_determine_locale", Value::Null, &[]);
        let loc = self.get_locale(ctx);
        let filtered = apply_filters(
            ctx,
            "determine_locale",
            Value::String(loc.into_bytes()),
            &[],
        );
        String::from_utf8_lossy(&filtered.to_string_bytes()).into_owned()
    }

    pub fn translate<C: HookContext>(&self, ctx: &mut C, text: &str, domain: &str) -> String {
        let base = self
            .translations
            .get(domain)
            .and_then(|m| m.get(text))
            .cloned()
            .unwrap_or_else(|| text.to_string());
        let args = [
            Value::String(text.as_bytes().to_vec()),
            Value::String(domain.as_bytes().to_vec()),
        ];
        let filtered = apply_filters(ctx, "gettext", Value::String(base.into_bytes()), &args);
        let filtered = apply_filters(ctx, &format!("gettext_{domain}"), filtered, &args);
        String::from_utf8_lossy(&filtered.to_string_bytes()).into_owned()
    }

    pub fn before_last_bar(text: &str) -> String {
        match text.rfind('|') {
            Some(pos) => text[..pos].to_string(),
            None => text.to_string(),
        }
    }

    pub fn translate_with_gettext_context<C: HookContext>(
        &self,
        ctx: &mut C,
        text: &str,
        context: &str,
        domain: &str,
    ) -> String {
        let key = format!("{context}\x04{text}");
        let base = self
            .translations
            .get(domain)
            .and_then(|m| m.get(&key))
            .cloned()
            .unwrap_or_else(|| text.to_string());
        let args = [
            Value::String(text.as_bytes().to_vec()),
            Value::String(context.as_bytes().to_vec()),
            Value::String(domain.as_bytes().to_vec()),
        ];
        let filtered = apply_filters(
            ctx,
            "gettext_with_context",
            Value::String(base.into_bytes()),
            &args,
        );
        let filtered = apply_filters(
            ctx,
            &format!("gettext_with_context_{domain}"),
            filtered,
            &args,
        );
        String::from_utf8_lossy(&filtered.to_string_bytes()).into_owned()
    }

    pub fn __<C: HookContext>(&self, ctx: &mut C, text: &str, domain: &str) -> String {
        self.translate(ctx, text, domain)
    }

    pub fn esc_attr__<C: HookContext>(&self, ctx: &mut C, text: &str, domain: &str) -> String {
        Self::esc_html_str(&self.translate(ctx, text, domain))
    }

    pub fn esc_html__<C: HookContext>(&self, ctx: &mut C, text: &str, domain: &str) -> String {
        Self::esc_html_str(&self.translate(ctx, text, domain))
    }

    pub fn _e<C: HookContext>(&self, ctx: &mut C, text: &str, domain: &str) -> String {
        self.translate(ctx, text, domain)
    }

    pub fn esc_attr_e<C: HookContext>(&self, ctx: &mut C, text: &str, domain: &str) -> String {
        self.esc_attr__(ctx, text, domain)
    }

    pub fn esc_html_e<C: HookContext>(&self, ctx: &mut C, text: &str, domain: &str) -> String {
        self.esc_html__(ctx, text, domain)
    }

    pub fn _x<C: HookContext>(
        &self,
        ctx: &mut C,
        text: &str,
        context: &str,
        domain: &str,
    ) -> String {
        self.translate_with_gettext_context(ctx, text, context, domain)
    }

    pub fn _ex<C: HookContext>(
        &self,
        ctx: &mut C,
        text: &str,
        context: &str,
        domain: &str,
    ) -> String {
        self.translate_with_gettext_context(ctx, text, context, domain)
    }

    pub fn esc_attr_x<C: HookContext>(
        &self,
        ctx: &mut C,
        text: &str,
        context: &str,
        domain: &str,
    ) -> String {
        Self::esc_html_str(&self.translate_with_gettext_context(ctx, text, context, domain))
    }

    pub fn esc_html_x<C: HookContext>(
        &self,
        ctx: &mut C,
        text: &str,
        context: &str,
        domain: &str,
    ) -> String {
        Self::esc_html_str(&self.translate_with_gettext_context(ctx, text, context, domain))
    }

    pub fn _n<C: HookContext>(
        &self,
        ctx: &mut C,
        single: &str,
        plural: &str,
        number: i64,
        domain: &str,
    ) -> String {
        let chosen = if number == 1 { single } else { plural };
        let args = [
            Value::String(single.as_bytes().to_vec()),
            Value::String(plural.as_bytes().to_vec()),
            Value::Int(number),
            Value::String(domain.as_bytes().to_vec()),
        ];
        let filtered = apply_filters(
            ctx,
            "ngettext",
            Value::String(chosen.as_bytes().to_vec()),
            &args,
        );
        let filtered = apply_filters(ctx, &format!("ngettext_{domain}"), filtered, &args);
        String::from_utf8_lossy(&filtered.to_string_bytes()).into_owned()
    }

    pub fn _nx<C: HookContext>(
        &self,
        ctx: &mut C,
        single: &str,
        plural: &str,
        number: i64,
        context: &str,
        domain: &str,
    ) -> String {
        let chosen = if number == 1 { single } else { plural };
        let args = [
            Value::String(single.as_bytes().to_vec()),
            Value::String(plural.as_bytes().to_vec()),
            Value::Int(number),
            Value::String(context.as_bytes().to_vec()),
            Value::String(domain.as_bytes().to_vec()),
        ];
        let filtered = apply_filters(
            ctx,
            "ngettext_with_context",
            Value::String(chosen.as_bytes().to_vec()),
            &args,
        );
        let filtered = apply_filters(
            ctx,
            &format!("ngettext_with_context_{domain}"),
            filtered,
            &args,
        );
        String::from_utf8_lossy(&filtered.to_string_bytes()).into_owned()
    }

    pub fn _n_noop(singular: &str, plural: &str, domain: Option<&str>) -> NoopedPlural {
        NoopedPlural {
            singular: singular.to_string(),
            plural: plural.to_string(),
            context: None,
            domain: domain.map(String::from),
        }
    }

    pub fn _nx_noop(
        singular: &str,
        plural: &str,
        context: &str,
        domain: Option<&str>,
    ) -> NoopedPlural {
        NoopedPlural {
            singular: singular.to_string(),
            plural: plural.to_string(),
            context: Some(context.to_string()),
            domain: domain.map(String::from),
        }
    }

    pub fn translate_nooped_plural<C: HookContext>(
        &self,
        ctx: &mut C,
        nooped: &NoopedPlural,
        count: i64,
        domain: &str,
    ) -> String {
        let dom = nooped.domain.as_deref().unwrap_or(domain);
        if let Some(ref c) = nooped.context {
            self._nx(ctx, &nooped.singular, &nooped.plural, count, c, dom)
        } else {
            self._n(ctx, &nooped.singular, &nooped.plural, count, dom)
        }
    }

    pub fn load_textdomain<C: HookContext>(
        &mut self,
        ctx: &mut C,
        domain: &str,
        mofile: &str,
    ) -> bool {
        let _ = apply_filters(ctx, "override_load_textdomain", Value::Bool(false), &[]);
        let _ = apply_filters(ctx, "pre_load_textdomain", Value::Null, &[]);
        let _ = apply_filters(
            ctx,
            "translation_file_format",
            Value::String(b"php".to_vec()),
            &[],
        );
        let _ = apply_filters(
            ctx,
            "load_textdomain_mofile",
            Value::String(mofile.as_bytes().to_vec()),
            &[],
        );
        let _ = apply_filters(
            ctx,
            "load_translation_file",
            Value::String(mofile.as_bytes().to_vec()),
            &[],
        );
        self.loaded_domains.insert(domain.to_string());
        do_action(
            ctx,
            "load_textdomain",
            &[
                Value::String(domain.as_bytes().to_vec()),
                Value::String(mofile.as_bytes().to_vec()),
            ],
        );
        true
    }

    pub fn unload_textdomain<C: HookContext>(&mut self, ctx: &mut C, domain: &str) -> bool {
        let _ = apply_filters(ctx, "override_unload_textdomain", Value::Bool(false), &[]);
        let existed = self.loaded_domains.remove(domain);
        do_action(
            ctx,
            "unload_textdomain",
            &[Value::String(domain.as_bytes().to_vec())],
        );
        existed
    }

    pub fn is_textdomain_loaded(&self, domain: &str) -> bool {
        self.loaded_domains.contains(domain)
    }

    pub fn has_translation(&self, domain: &str) -> bool {
        self.loaded_domains.contains(domain)
    }

    pub fn load_default_textdomain<C: HookContext>(&mut self, ctx: &mut C) -> bool {
        self.load_textdomain(ctx, "default", "en_US.mo")
    }

    pub fn load_plugin_textdomain<C: HookContext>(&mut self, ctx: &mut C, domain: &str) -> bool {
        self.load_textdomain(ctx, domain, &format!("{domain}.mo"))
    }

    pub fn load_muplugin_textdomain<C: HookContext>(&mut self, ctx: &mut C, domain: &str) -> bool {
        self.load_textdomain(ctx, domain, &format!("{domain}.mo"))
    }

    pub fn load_theme_textdomain<C: HookContext>(&mut self, ctx: &mut C, domain: &str) -> bool {
        self.load_textdomain(ctx, domain, &format!("{domain}.mo"))
    }

    pub fn load_child_theme_textdomain<C: HookContext>(
        &mut self,
        ctx: &mut C,
        domain: &str,
    ) -> bool {
        self.load_textdomain(ctx, domain, &format!("{domain}.mo"))
    }

    pub fn load_script_textdomain<C: HookContext>(
        &self,
        ctx: &mut C,
        _handle: &str,
        _domain: &str,
    ) -> Option<String> {
        let _ = apply_filters(
            ctx,
            "load_script_textdomain_relative_path",
            Value::Null,
            &[],
        );
        let _ = apply_filters(ctx, "pre_load_script_translations", Value::Null, &[]);
        let _ = apply_filters(ctx, "load_script_translation_file", Value::Null, &[]);
        let _ = apply_filters(ctx, "load_script_translations", Value::Null, &[]);
        None
    }

    pub fn load_script_translations(
        &self,
        _file: &str,
        _handle: &str,
        _domain: &str,
    ) -> Option<String> {
        None
    }

    pub fn _load_script_textdomain_from_src(&self, _src: &str, _domain: &str) -> Option<String> {
        None
    }

    pub fn load_script_module_textdomain(&self, _id: &str, _domain: &str) -> Option<String> {
        None
    }

    pub fn _load_textdomain_just_in_time(&self, domain: &str) -> bool {
        self.is_textdomain_loaded(domain)
    }

    pub fn get_translations_for_domain(&self, domain: &str) -> BTreeMap<String, String> {
        self.translations.get(domain).cloned().unwrap_or_default()
    }

    pub fn get_available_languages<C: HookContext>(&self, ctx: &mut C) -> Vec<String> {
        let _ = apply_filters(ctx, "get_available_languages", Value::Null, &[]);
        self.available_languages.clone()
    }

    pub fn wp_get_installed_translations(&self) -> BTreeMap<String, Vec<String>> {
        BTreeMap::new()
    }

    pub fn wp_get_pomo_file_data(&self, _po_file: &str) -> BTreeMap<String, String> {
        BTreeMap::new()
    }

    pub fn wp_get_l10n_php_file_data(&self, _php_file: &str) -> BTreeMap<String, String> {
        BTreeMap::new()
    }

    pub fn is_rtl(&self) -> bool {
        self.rtl
    }

    pub fn switch_to_locale(&mut self, locale: &str) -> bool {
        if self.locale == locale {
            return false;
        }
        self.locale_stack.push(self.locale.clone());
        self.locale = locale.to_string();
        true
    }

    pub fn switch_to_user_locale(&mut self, user_locale: &str) -> bool {
        self.switch_to_locale(user_locale)
    }

    pub fn restore_previous_locale(&mut self) -> Option<String> {
        let prev = self.locale_stack.pop()?;
        self.locale = prev.clone();
        Some(prev)
    }

    pub fn restore_current_locale(&mut self) -> Option<String> {
        if self.locale_stack.is_empty() {
            return None;
        }
        let orig = self.locale_stack.remove(0);
        self.locale_stack.clear();
        self.locale = orig.clone();
        Some(orig)
    }

    pub fn is_locale_switched(&self) -> bool {
        !self.locale_stack.is_empty()
    }

    pub fn translate_settings_using_i18n_schema(
        settings: BTreeMap<String, String>,
    ) -> BTreeMap<String, String> {
        settings
    }

    pub fn wp_get_list_item_separator() -> &'static str {
        ", "
    }

    pub fn wp_get_word_count_type() -> &'static str {
        "words"
    }

    fn esc_html_str(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    }
}
