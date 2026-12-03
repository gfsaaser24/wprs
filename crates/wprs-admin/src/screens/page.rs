//! Shared admin request state and the page frame: admin-header.php,
//! WP_Screen::render_screen_meta, menu-header.php and admin-footer.php.
use super::menu::Menu;
pub(crate) use super::screen::Screen;
use super::{Result, require_unhooked, text, unsupported};
use crate::{Ctx, login};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock, RwLock};
use wprs_auth::cookie::AuthContext;
use wprs_cache::{SharedGroup, SqlDepMask};
use wprs_hooks::{HookContext, do_action};
use wprs_php::{Key, Value};
use wprs_query::QueryContext as _;
use wprs_scripts::{BaseDependencies, Dependencies, Dependency, Kind, L10n, Ver};
use wprs_theme::ThemeContext;

#[inline]
pub(crate) fn lossy(value: &[u8]) -> String {
    match std::str::from_utf8(value) {
        Ok(s) => s.to_owned(),
        Err(_) => String::from_utf8_lossy(value).into_owned(),
    }
}

#[inline]
pub(crate) fn push_lossy(out: &mut String, value: &[u8]) {
    match std::str::from_utf8(value) {
        Ok(s) => out.push_str(s),
        Err(_) => out.push_str(&String::from_utf8_lossy(value)),
    }
}

pub(crate) fn option(ctx: &mut Ctx, name: &str) -> Result<Value> {
    wprs_options::get(ctx, name, None).map_err(|e| e.to_string())
}

pub(crate) fn option_bytes(ctx: &mut Ctx, name: &str) -> Result<Vec<u8>> {
    Ok(match option(ctx, name)? {
        Value::String(s) => s,
        Value::Int(n) => n.to_string().into_bytes(),
        Value::Bool(true) => b"1".to_vec(),
        Value::Null | Value::Bool(false) => Vec::new(),
        _ => return unsupported(&format!("non-scalar {name} option")),
    })
}

pub(crate) fn esc_html(ctx: &mut Ctx, value: &[u8]) -> Result<String> {
    login::esc_html(ctx, value).map(|v| lossy(&v))
}

pub(crate) fn esc_attr(ctx: &mut Ctx, value: &[u8]) -> Result<String> {
    wprs_feeds::content::esc_attr(ctx, value)
        .map(|v| lossy(&v))
        .map_err(|e| e.to_string())
}

pub(crate) fn esc_url(ctx: &mut Ctx, value: &[u8]) -> Result<String> {
    wprs_feeds::content::esc_url(ctx, value)
        .map(|v| lossy(&v))
        .map_err(|e| e.to_string())
}

/// formatting.php::esc_js().
pub(crate) fn esc_js(ctx: &mut Ctx, value: &str) -> Result<String> {
    let escaped =
        wprs_formatting::escaping::esc_js(ctx, value.as_bytes()).map_err(|e| e.to_string())?;
    match escaped {
        Value::String(bytes) => Ok(lossy(&bytes)),
        _ => unsupported("js_escape filter returning a non-string"),
    }
}

/// sanitize_html_class( $class, $fallback ).
pub(crate) fn sanitize_html_class(ctx: &mut Ctx, class: &[u8], fallback: &str) -> Result<String> {
    require_unhooked(ctx, "sanitize_html_class")?;
    let sanitized = sanitize_html_class_bytes(class);
    if sanitized.is_empty() && !fallback.is_empty() {
        return sanitize_html_class(ctx, fallback.as_bytes(), "");
    }
    Ok(lossy(&sanitized))
}

pub(super) fn sanitize_html_class_bytes(class: &[u8]) -> Vec<u8> {
    let mut stripped = Vec::new();
    let mut i = 0;
    while i < class.len() {
        if class[i] == b'%'
            && class.get(i + 1).is_some_and(u8::is_ascii_hexdigit)
            && class.get(i + 2).is_some_and(u8::is_ascii_hexdigit)
        {
            i += 3;
            continue;
        }
        stripped.push(class[i]);
        i += 1;
    }
    stripped
        .into_iter()
        .filter(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-')
        .collect()
}

/// get_user_option( $option, $user_id ): the blog-prefixed meta key first,
/// then the plain one; values pass through the stored-value codec.
pub(crate) fn user_option(ctx: &mut Ctx, user_id: u64, name: &str) -> Result<Value> {
    require_unhooked(ctx, &format!("get_user_option_{name}"))?;
    if name
        .bytes()
        .any(|b| !(b.is_ascii_alphanumeric() || b == b'_' || b == b'-'))
    {
        return unsupported("user option names outside the safe subset");
    }
    let p = ctx.table_prefix();
    let uid = user_id as i64;
    let prefixed = format!("{p}{name}");
    for meta_key in [prefixed.as_bytes(), name.as_bytes()] {
        let rows =
            wprs_query::cache::get_meta_values(ctx, wprs_cache::MetaGroup::User, uid, meta_key)
                .map_err(|e| e.to_string())?;
        if let Some(value) = rows.first() {
            return Ok(wprs_php::storage::decode_stored(value));
        }
    }
    Ok(Value::Bool(false))
}

/// update_user_option( $user_id, $name, $value, false ): update_user_meta on
/// the blog-prefixed key (update_metadata: no write when the single stored
/// value is unchanged, add_metadata when the key is absent). Only values
/// that need no SQL escaping and that maybe_serialize stores verbatim.
pub(crate) fn update_user_option(
    ctx: &mut Ctx,
    user_id: u64,
    name: &str,
    value: &str,
) -> Result<()> {
    for hook in [
        "sanitize_user_meta_{name}",
        "update_user_metadata",
        "add_user_metadata",
        "update_user_meta",
        "updated_user_meta",
        "add_user_meta",
        "added_user_meta",
    ] {
        require_unhooked(ctx, &hook.replace("{name}", name))?;
    }
    let safe = |s: &str| {
        s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'=' | b'&'))
    };
    if !safe(name) || !safe(value) || value.starts_with(['{', '[', '"']) {
        return unsupported("user option values outside the safe subset");
    }
    let p = ctx.table_prefix();
    let key = format!("{p}{name}");
    let existing = ctx
        .query_column(&format!(
            "SELECT meta_value FROM {p}usermeta WHERE user_id = {user_id} AND meta_key = '{key}'"
        ))
        .map_err(|e| e.to_string())?;
    match existing.as_slice() {
        [] => {
            ctx.query_rows(&format!(
                "INSERT INTO {p}usermeta (user_id, meta_key, meta_value) VALUES ({user_id}, '{key}', '{value}')"
            ))
            .map_err(|e| e.to_string())?;
            wprs_query::cache::clean_meta_cache(ctx, wprs_cache::MetaGroup::User, user_id as i64);
        }
        [old] if old.as_slice() == value.as_bytes() => {}
        [_] => {
            ctx.query_rows(&format!(
                "UPDATE {p}usermeta SET meta_value = '{value}' WHERE user_id = {user_id} AND meta_key = '{key}'"
            ))
            .map_err(|e| e.to_string())?;
            wprs_query::cache::clean_meta_cache(ctx, wprs_cache::MetaGroup::User, user_id as i64);
        }
        _ => return unsupported("user options stored more than once"),
    }
    Ok(())
}

pub(crate) fn nonce(ctx: &mut Ctx, action: &str) -> Result<String> {
    ctx.theme_nonce(action.as_bytes())
        .map(|n| lossy(&n))
        .map_err(|e| e.to_string())
}

/// One authenticated admin request: the globals admin.php and its includes
/// share ($pagenow, $menu, $submenu, $title, $parent_file, the dependency
/// registries, the current screen).
pub(crate) struct Admin {
    pub pagenow: &'static str,
    pub user_id: u64,
    pub hook_suffix: String,
    pub typenow: String,
    pub title: String,
    pub parent_file: String,
    pub submenu_file: Option<String>,
    pub menu: Menu,
    pub screen: Screen,
    pub scripts: Dependencies,
    pub styles: Dependencies,
    pub modules: wprs_scripts::modules::ScriptModules,
    pub user_settings: String,
    pub headers: Vec<(String, String)>,
    /// Dashboard meta boxes: (id, title, side context).
    pub dashboard_widgets: Vec<(String, String, bool)>,
    pub pending_widgets: Vec<super::dashboard::Widget>,
    /// WP_List_Table instances whose _js_vars print on admin_footer.
    pub list_tables: usize,
    /// Screen-specific admin_footer output before the list tables' vars.
    pub admin_footer: String,
    /// wp_editor() ran: _WP_Editors prints its footer scripts and dialog.
    pub editor_used: bool,
    /// The quicktags-only wp_editor() ids in call order (tinyMCEPreInit's
    /// qtInit); empty means the dashboard's single replycontent editor.
    pub quicktags_editors: Vec<&'static str>,
    /// Scripts the page body enqueued (after admin-header.php's).
    pub body_scripts: Vec<&'static str>,
    /// Screen-specific admin_head callbacks added after the core ones.
    pub admin_head: String,
    /// Screen-specific admin_print_footer_scripts callbacks (priority 10,
    /// after _wp_footer_scripts).
    pub footer_scripts: String,
    /// add_settings_error() calls of this request: (code, message, type).
    pub settings_errors: Vec<(String, String, String)>,
    /// `$_GET['settings-updated']` is set and truthy (get_settings_errors()).
    pub settings_updated: bool,
    /// _WP_Editors::enqueue_default_editor() ran (print_default_editor_scripts).
    pub default_editor: bool,
    /// wp_enqueue_media() ran (wp_print_media_templates on admin_footer).
    pub media_templates: bool,
    /// widgets.php: the core widgets' admin_print_scripts-widgets.php and
    /// admin_head-widgets.php callbacks run in the header.
    pub widgets_screen: bool,
    /// admin_footer-{$hook_suffix} output (after the footer scripts).
    pub screen_footer: String,
    /// $_GET['error'] is 'deprecated' (the media templates' notice).
    pub media_deprecated: bool,
    /// A removable_query_args filter that replaces the list (upload.php's
    /// grid mode: only 'error').
    pub removable_query_args: Option<&'static [&'static str]>,
    /// The admin_body_class filter's result (classes before the core ones).
    pub admin_body_class: String,
    /// print_emoji_detection_script stays on admin_print_scripts.
    pub emoji_detection: bool,
    /// WP_Screen::$action ('add' on post-new.php).
    pub screen_action: String,
    /// admin-header.php's post editor screen title for an existing post.
    pub edit_title: Option<String>,
    /// The toolbar's view/preview node on an existing post's screen.
    pub toolbar_edit_node: Option<(String, String, String, String)>,
    caps: HashMap<String, bool>,
    loaded_locale: Option<Arc<wprs_i18n::LoadedLocale>>,
}

impl Admin {
    pub fn new(ctx: &mut Ctx, pagenow: &'static str) -> Result<Self> {
        let site = lossy(&option_bytes(ctx, "siteurl")?);
        let is_classic = wprs_theme::classic::loaded(ctx).is_some();
        let (scripts, styles) = admin_registries(&site, is_classic);
        Ok(Self {
            pagenow,
            user_id: ctx.current_user,
            hook_suffix: String::new(),
            typenow: String::new(),
            title: String::new(),
            parent_file: String::new(),
            submenu_file: None,
            menu: Menu::default(),
            screen: Screen::site_admin(),
            scripts,
            styles,
            modules: Default::default(),
            user_settings: String::new(),
            headers: Vec::new(),
            dashboard_widgets: Vec::new(),
            pending_widgets: Vec::new(),
            list_tables: 0,
            admin_footer: String::new(),
            editor_used: false,
            quicktags_editors: Vec::new(),
            body_scripts: Vec::new(),
            admin_head: String::new(),
            footer_scripts: String::new(),
            settings_errors: Vec::new(),
            settings_updated: false,
            default_editor: false,
            media_templates: false,
            widgets_screen: false,
            screen_footer: String::new(),
            media_deprecated: false,
            removable_query_args: None,
            admin_body_class: String::new(),
            emoji_detection: true,
            screen_action: String::new(),
            edit_title: None,
            toolbar_edit_node: None,
            caps: HashMap::new(),
            loaded_locale: None,
        })
    }

    /// Cached per-request merged admin locale catalog.
    pub fn locale(&mut self, ctx: &mut Ctx) -> Result<Arc<wprs_i18n::LoadedLocale>> {
        if let Some(loaded) = &self.loaded_locale {
            return Ok(Arc::clone(loaded));
        }
        let loaded = admin_locale(ctx, self.user_id)?;
        self.loaded_locale = Some(Arc::clone(&loaded));
        Ok(loaded)
    }

    /// current_user_can( $cap ) without arguments.
    pub fn can(&mut self, ctx: &mut Ctx, cap: &str) -> Result<bool> {
        if let Some(cached) = self.caps.get(cap) {
            return Ok(*cached);
        }
        let can = wprs_auth::capabilities::current_user_can(ctx, cap.as_bytes(), &[])
            .map_err(|e| e.to_string())?;
        self.caps.insert(cap.into(), can);
        Ok(can)
    }

    /// An IFRAME_REQUEST never shows the admin bar: _wp_admin_bar_init()
    /// (admin_init) queues nothing and the toolbar is not rendered.
    pub fn drop_admin_bar(&mut self, ctx: &mut Ctx) {
        self.scripts.queue.retain(|h| h != "admin-bar");
        self.styles.queue.retain(|h| h != "admin-bar");
        ctx.theme.admin_bar = false;
    }

    pub fn enqueue_script(&mut self, handle: &str) -> Result<()> {
        self.scripts.enqueue(handle).map_err(|e| e.to_string())
    }
    pub fn enqueue_style(&mut self, handle: &str) -> Result<()> {
        self.styles.enqueue(handle).map_err(|e| e.to_string())
    }
}

struct BaseRegistries {
    raw_scripts: Arc<BaseDependencies>,
    admin_scripts: Arc<BaseDependencies>,
    styles_block: Arc<BaseDependencies>,
    styles_classic: Arc<BaseDependencies>,
}

fn base_registries() -> &'static BaseRegistries {
    static BASES: OnceLock<BaseRegistries> = OnceLock::new();
    BASES.get_or_init(|| {
        let data: serde_json::Value =
            serde_json::from_str(wprs_scripts::defaults::ASSET_REGISTRY_JSON)
                .expect("valid pinned asset registry");
        let version = data["version"].as_str().unwrap_or_default().to_string();
        let mut raw_scripts = Dependencies::new(
            Kind::Scripts,
            "",
            &version,
            &["/wp-admin/js/", "/wp-includes/js/"],
        );
        let mut styles_classic = Dependencies::new(
            Kind::Styles,
            "",
            &version,
            &["/wp-admin/", "/wp-includes/css/"],
        );
        for (kind, registry) in [
            ("scripts", &mut raw_scripts),
            ("styles", &mut styles_classic),
        ] {
            let items = data[kind].as_object().expect("valid asset registry object");
            for (handle, item) in items {
                let ver = match &item["ver"] {
                    serde_json::Value::Null => Ver::Null,
                    serde_json::Value::Bool(false) => Ver::Default,
                    serde_json::Value::String(v) => Ver::Text(v.clone()),
                    _ => panic!("unexpected version for {handle}"),
                };
                let deps: Vec<&str> = item["deps"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|d| d.as_str())
                    .collect();
                let footer = kind == "scripts" && item["args"] == serde_json::json!(1);
                let src = match &item["src"] {
                    serde_json::Value::String(src) => Some(src.as_str()),
                    _ => None,
                };
                let mut dependency = Dependency::new(handle, src, &deps, ver, footer);
                dependency.module_dependencies = item["extra"]["module_dependencies"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|m| m["id"].as_str().or_else(|| m.as_str()))
                    .map(str::to_string)
                    .collect();
                if item["src"] == serde_json::Value::Bool(true) {
                    // Resolved through wp_style_loader_src when enqueued.
                    dependency.bool_src = Some(String::new());
                }
                if kind == "styles"
                    && let Some(media) = item["args"].as_str()
                {
                    dependency.media = Some(media.into());
                }
                registry.add(dependency);
            }
        }
        // Build block-theme styles variant with classic layout dependency removed.
        let mut styles_block = styles_classic.clone();
        styles_block.remove_dependency("wp-edit-blocks", "wp-editor-classic-layout-styles");

        // Build pre-localized admin scripts base with all request-invariant
        // localizations, translations, and inline scripts baked in once.
        let mut admin_scripts = raw_scripts.clone();
        super::media::apply_plupload_handlers_l10n(&mut admin_scripts)
            .expect("pinned plupload-handlers l10n");
        let l = |s: &str| L10n::Text(s.into());
        admin_scripts
            .localize(
                "common",
                "bulkActionObserverIds",
                vec![
                    ("bulk_action".into(), l("action")),
                    ("changeit".into(), l("new_role")),
                ],
            )
            .expect("pinned bulkActionObserverIds");
        for handle in [
            "common",
            "password-strength-meter",
            "user-profile",
            "wp-pointer",
            "wp-auth-check",
            "site-icon",
            "wp-theme-plugin-editor",
            "password-toggle",
            "application-passwords",
            "auth-app",
            "media-views",
            "media-editor",
            "wp-a11y",
            "wp-annotations",
            "wp-block-directory",
            "wp-block-editor",
            "wp-blocks",
            "wp-commands",
            "wp-components",
            "wp-core-commands",
            "wp-core-data",
            "wp-keycodes",
            "wp-list-reusable-blocks",
            "wp-media-utils",
            "wp-patterns",
            "wp-react-i18n",
            "wp-reusable-blocks",
            "wp-rich-text",
            "wp-server-side-render",
            "wp-widgets",
        ] {
            admin_scripts.set_translations(handle);
        }
        let packages: Vec<String> = admin_scripts
            .iter_registered()
            .filter(|d| {
                d.src
                    .as_deref()
                    .is_some_and(|src| src.starts_with("/wp-includes/js/dist/"))
                    && d.deps.iter().any(|dep| dep == "wp-i18n")
            })
            .map(|d| d.handle.clone())
            .collect();
        for handle in packages {
            admin_scripts.set_translations(&handle);
        }
        // Static media script localizations.
        admin_scripts.localize_raw(
            "media-models",
            "_wpMediaModelsL10n",
            "{\"settings\":{\"ajaxurl\":\"/wp-admin/admin-ajax.php\",\"post\":{\"id\":0}}}",
        );
        admin_scripts.localize_raw(
            "wp-plupload",
            "pluploadL10n",
            super::media_enqueue::plupload_l10n_json(),
        );
        admin_scripts.add_inline_script(
            "mediaelement-core",
            super::media_enqueue::mejs_l10n_script(),
            false,
        );
        admin_scripts.localize_raw(
            "mediaelement",
            "_wpmejsSettings",
            "{\"pluginPath\":\"/wp-includes/js/mediaelement/\",\"classPrefix\":\"mejs-\",\"stretching\":\"responsive\",\"audioShortcodeLibrary\":\"mediaelement\",\"videoShortcodeLibrary\":\"mediaelement\"}",
        );
        // Static default package inline scripts & dependencies.
        admin_scripts.add_inline_script("lodash", "window.lodash = _.noConflict();", true);
        admin_scripts.add_inline_script("editor", "window.wp.oldEditor = window.wp.editor;", true);
        admin_scripts.add_inline_script(
            "wp-editor",
            "Object.assign( window.wp.editor, window.wp.oldEditor );",
            true,
        );
        admin_scripts.add_dependency("wp-api-fetch", "wp-hooks");
        // Static wp_default_scripts localizations.
        admin_scripts.localize_raw(
            "wp-ajax-response",
            "wpAjax",
            "{\"noPerm\":\"Sorry, you are not allowed to do that.\",\"broken\":\"An error occurred while processing your request. Please try again later.\"}",
        );
        admin_scripts.localize_raw(
            "quicktags",
            "quicktagsL10n",
            "{\"closeAllOpenTags\":\"Close all open tags\",\"closeTags\":\"close tags\",\"enterURL\":\"Enter the URL\",\"enterImageURL\":\"Enter the URL of the image\",\"enterImageDescription\":\"Enter a description of the image\",\"textdirection\":\"text direction\",\"toggleTextdirection\":\"Switch Editor Text Direction\",\"dfw\":\"Distraction-free writing mode\",\"strong\":\"Bold\",\"strongClose\":\"Close bold tag\",\"em\":\"Italic\",\"emClose\":\"Close italic tag\",\"link\":\"Insert link\",\"blockquote\":\"Blockquote\",\"blockquoteClose\":\"Close blockquote tag\",\"del\":\"Deleted text (strikethrough)\",\"delClose\":\"Close deleted text tag\",\"ins\":\"Inserted text\",\"insClose\":\"Close inserted text tag\",\"image\":\"Insert image\",\"ul\":\"Bulleted list\",\"ulClose\":\"Close bulleted list tag\",\"ol\":\"Numbered list\",\"olClose\":\"Close numbered list tag\",\"li\":\"List item\",\"liClose\":\"Close list item tag\",\"code\":\"Code\",\"codeClose\":\"Close code tag\",\"more\":\"Insert Read More tag\"}",
        );
        admin_scripts.localize_raw(
            "wplink",
            "wpLinkL10n",
            "{\"title\":\"Insert/edit link\",\"update\":\"Update\",\"save\":\"Add Link\",\"noTitle\":\"(no title)\",\"noMatchesFound\":\"No results found.\",\"linkSelected\":\"Link selected.\",\"linkInserted\":\"Link inserted.\",\"minInputLength\":\"3\"}",
        );
        admin_scripts.localize_raw(
            "word-count",
            "wordCountL10n",
            "{\"type\":\"words\",\"shortcodes\":[\"wp_caption\",\"caption\",\"gallery\",\"playlist\",\"audio\",\"video\",\"embed\"]}",
        );
        admin_scripts.localize_raw(
            "admin-comments",
            "adminCommentsSettings",
            "{\"hotkeys_highlight_first\":\"\",\"hotkeys_highlight_last\":\"\"}",
        );
        admin_scripts.localize_raw(
            "wp-util",
            "_wpUtilSettings",
            "{\"ajax\":{\"url\":\"/wp-admin/admin-ajax.php\"}}",
        );
        admin_scripts.add_inline_script("jquery-ui-core", "jQuery.uiBackCompat = true;", false);
        admin_scripts.localize_raw(
            "password-strength-meter",
            "pwsL10n",
            "{\"unknown\":\"Password strength unknown\",\"short\":\"Very weak\",\"bad\":\"Weak\",\"good\":\"Medium\",\"strong\":\"Strong\",\"mismatch\":\"Mismatch\"}",
        );

        BaseRegistries {
            raw_scripts: Arc::new(raw_scripts.into_base()),
            admin_scripts: Arc::new(admin_scripts.into_base()),
            styles_block: Arc::new(styles_block.into_base()),
            styles_classic: Arc::new(styles_classic.into_base()),
        }
    })
}

/// Zero-copy copy-on-write admin registries backed by the process-wide `OnceLock` bases.
fn admin_registries(site: &str, is_classic: bool) -> (Dependencies, Dependencies) {
    let bases = base_registries();
    let scripts = Dependencies::from_base(Arc::clone(&bases.admin_scripts), site);
    let styles = Dependencies::from_base(
        Arc::clone(if is_classic {
            &bases.styles_classic
        } else {
            &bases.styles_block
        }),
        site,
    );
    (scripts, styles)
}

/// `wp_print_scripts( $handles )` for media/embed Ajax previews.
pub(crate) fn print_media_scripts(ctx: &mut Ctx, handles: &[&str]) -> Result<String> {
    let site = lossy(&option_bytes(ctx, "siteurl")?);
    let mut scripts = Dependencies::from_base(Arc::clone(&base_registries().raw_scripts), &site);
    super::media_enqueue::localize_mediaelement_scripts(ctx, &mut scripts)?;
    let mut out = Vec::new();
    wprs_scripts::print_handles(ctx, &mut scripts, handles, &mut out).map_err(|e| e.to_string())?;
    Ok(lossy(&out))
}

/// `get_user_locale()`: user's `locale` meta if non-empty, else site `WPLANG`, else `"en_US"`.
pub(crate) fn user_locale(ctx: &mut Ctx, user_id: u64) -> Result<String> {
    let locale = user_option(ctx, user_id, "locale")?;
    if let Value::String(bytes) = locale
        && !bytes.is_empty()
    {
        return Ok(lossy(&bytes));
    }
    let site = option_bytes(ctx, "WPLANG")?;
    if !site.is_empty() {
        return Ok(lossy(&site));
    }
    Ok("en_US".to_owned())
}

/// Load the merged `wp-admin` locale catalog (`{locale}.mo` + `admin-{locale}.mo`).
pub(crate) fn admin_locale(
    ctx: &mut Ctx,
    user_id: u64,
) -> Result<std::sync::Arc<wprs_i18n::LoadedLocale>> {
    let locale = user_locale(ctx, user_id)?;
    let lang_dir = crate::login::INSTALL_ROOT
        .get()
        .map(|r| r.join("wp-content").join("languages"));
    Ok(wprs_i18n::load_admin_locale(lang_dir.as_deref(), &locale))
}

/// Translate a string through the merged admin catalog (zero-cost pass-through for `en_US`).
pub(crate) fn tr_admin(loaded: &wprs_i18n::LoadedLocale, text: &str) -> String {
    if loaded.locale == "en_US" {
        text.to_owned()
    } else {
        loaded.catalog.translate(text, None).to_owned()
    }
}

/// Cached `(moment.updateLocale(...), wp.date.setSettings(...))` inline scripts
/// keyed by the exact deterministic locale/format/timezone parameters.
#[allow(clippy::too_many_arguments)]
fn cached_moment_and_date_scripts(
    loaded: &wprs_i18n::LoadedLocale,
    locale: &str,
    start_of_week: i64,
    time_format: &str,
    date_format: &str,
    timezone: &str,
    abbr: &str,
    offset_string: &str,
    offset: f64,
) -> (Arc<str>, Arc<str>) {
    type DateKey = (String, i64, String, String, String, String, String);
    type DateScriptPair = (Arc<str>, Arc<str>);
    type DateScriptCache = RwLock<HashMap<DateKey, DateScriptPair>>;
    static CACHE: OnceLock<DateScriptCache> = OnceLock::new();
    let cache = CACHE.get_or_init(|| RwLock::new(HashMap::new()));
    let key = (
        locale.to_owned(),
        start_of_week,
        time_format.to_owned(),
        date_format.to_owned(),
        timezone.to_owned(),
        abbr.to_owned(),
        offset_string.to_owned(),
    );
    if let Ok(guard) = cache.read()
        && let Some(hit) = guard.get(&key)
    {
        return (Arc::clone(&hit.0), Arc::clone(&hit.1));
    }
    let months = serde_json::json!(loaded.wp_locale.month);
    let months_short = serde_json::json!(loaded.wp_locale.month_abbrev);
    let weekdays = serde_json::json!(loaded.wp_locale.weekday);
    let weekdays_short = serde_json::json!(loaded.wp_locale.weekday_abbrev);
    let moment = serde_json::json!({
        "months": months, "monthsShort": months_short, "weekdays": weekdays,
        "weekdaysShort": weekdays_short, "week": {"dow": start_of_week},
        "longDateFormat": {"LT": time_format, "LTS": null, "L": null, "LL": date_format,
            "LLL": "F j, Y g:i a", "LLLL": null}
    });
    let moment_js: Arc<str> =
        format!("moment.updateLocale( '{locale}', {} );", php_json(&moment)).into();
    let offset_json = if offset.fract() == 0.0 {
        serde_json::json!(offset as i64)
    } else {
        serde_json::json!(offset)
    };
    let date = serde_json::json!({
        "l10n": {"locale": locale, "months": months, "monthsShort": months_short,
            "weekdays": weekdays, "weekdaysShort": weekdays_short,
            "meridiem": {
                "am": loaded.wp_locale.meridiem_am_lower,
                "pm": loaded.wp_locale.meridiem_pm_lower,
                "AM": loaded.wp_locale.meridiem_am_upper,
                "PM": loaded.wp_locale.meridiem_pm_upper
            },
            "relative": {"future": tr_admin(loaded, "%s from now"), "past": tr_admin(loaded, "%s ago"),
                "s": tr_admin(loaded, "a second"), "ss": tr_admin(loaded, "%d seconds"),
                "m": tr_admin(loaded, "a minute"), "mm": tr_admin(loaded, "%d minutes"),
                "h": tr_admin(loaded, "an hour"), "hh": tr_admin(loaded, "%d hours"),
                "d": tr_admin(loaded, "a day"), "dd": tr_admin(loaded, "%d days"),
                "M": tr_admin(loaded, "a month"), "MM": tr_admin(loaded, "%d months"),
                "y": tr_admin(loaded, "a year"), "yy": tr_admin(loaded, "%d years")},
            "startOfWeek": start_of_week},
        "formats": {"time": time_format, "date": date_format, "datetime": "F j, Y g:i a",
            "datetimeAbbreviated": "M j, Y g:i a"},
        "timezone": {"offset": offset_json,
            "offsetFormatted": offset_string.replace(".25", ":15").replace(".5", ":30").replace(".75", ":45"),
            "string": timezone, "abbr": abbr}
    });
    let date_js: Arc<str> = format!("wp.date.setSettings( {} );", php_json(&date)).into();
    if let Ok(mut guard) = cache.write() {
        if guard.len() > 256 {
            guard.clear();
        }
        guard.insert(key, (Arc::clone(&moment_js), Arc::clone(&date_js)));
    }
    (moment_js, date_js)
}

/// The request-dependent extra data of the registered scripts and styles
/// (wp_default_scripts at init, wp_default_packages_inline_scripts and the
/// callbacks that localize later). Every request-invariant payload is
/// pre-baked in [`base_registries`].
pub(crate) fn localize(ctx: &mut Ctx, admin: &mut Admin) -> Result<()> {
    let uid = admin.user_id;
    let l = |s: &str| L10n::Text(s.into());
    let err = |e: wprs_scripts::ScriptError| e.to_string();
    // wp_default_scripts (did_action( 'init' )).
    admin
        .scripts
        .localize(
            "utils",
            "userSettings",
            vec![
                ("url".into(), l("/")),
                ("uid".into(), l(&uid.to_string())),
                ("time".into(), l(&ctx.now().to_string())),
                ("secure".into(), l("")),
            ],
        )
        .map_err(err)?;
    require_unhooked(ctx, "bulk_action_observer_ids")?;
    require_unhooked(ctx, "heartbeat_settings")?;
    let heartbeat = nonce(ctx, "heartbeat-nonce")?;
    let mut heartbeat_settings = vec![("nonce".into(), l(&heartbeat))];
    if matches!(admin.pagenow, "post.php" | "post-new.php") {
        heartbeat_settings.push(("suspension".into(), l("disable")));
    }
    if admin.pagenow == "customize.php" {
        heartbeat_settings.push(("screenId".into(), l("customize")));
    }
    admin
        .scripts
        .localize("heartbeat", "heartbeatSettings", heartbeat_settings)
        .map_err(err)?;
    super::media_enqueue::localize_media_scripts_dynamic(ctx, admin)?;
    // wp-i18n's text direction (wp_default_packages_scripts).
    let loaded = admin.locale(ctx)?;
    let locale = loaded.locale.as_str();
    let is_rtl = loaded.wp_locale.is_rtl();
    admin.scripts.locale = locale.to_owned();
    admin.scripts.languages_dir = crate::login::INSTALL_ROOT
        .get()
        .map(|r| r.join("wp-content").join("languages"));
    if is_rtl {
        admin.styles.text_direction = "rtl".into();
    }
    let dir_js = if is_rtl {
        "wp.i18n.setLocaleData( { 'text direction\\u0004ltr': [ 'rtl' ] } );"
    } else {
        "wp.i18n.setLocaleData( { 'text direction\\u0004ltr': [ 'ltr' ] } );"
    };
    admin.scripts.add_inline_script("wp-i18n", dir_js, true);
    let start_of_week = match option(ctx, "start_of_week")? {
        Value::Int(n) => n,
        Value::String(s) => text(&s).to_int(),
        _ => 0,
    };
    let time_format = lossy(&option_bytes(ctx, "time_format")?);
    let date_format = lossy(&option_bytes(ctx, "date_format")?);
    // wp_default_packages_inline_scripts.
    let rest = rest_url(ctx)?;
    admin.scripts.add_inline_script(
        "wp-api-fetch",
        &format!("wp.apiFetch.use( wp.apiFetch.createRootURLMiddleware( \"{rest}\" ) );"),
        true,
    );
    let rest_nonce = nonce(ctx, "wp_rest")?;
    let ajax = lossy(&login::admin_url(
        ctx,
        "admin-ajax.php?action=rest-nonce",
        "admin",
    )?);
    admin.scripts.add_inline_script(
        "wp-api-fetch",
        &format!(
            "wp.apiFetch.nonceMiddleware = wp.apiFetch.createNonceMiddleware( \"{rest_nonce}\" );\nwp.apiFetch.use( wp.apiFetch.nonceMiddleware );\nwp.apiFetch.use( wp.apiFetch.mediaUploadMiddleware );\nwp.apiFetch.nonceEndpoint = \"{ajax}\";"
        ),
        true,
    );
    let preferences = user_meta(
        ctx,
        uid,
        &format!("{}persisted_preferences", ctx.table_prefix()),
    )?;
    // wp_json_encode( get_user_meta( ..., true ), JSON_HEX_TAG | JSON_UNESCAPED_SLASHES ).
    fn plain(value: &Value) -> bool {
        match value {
            Value::Null | Value::Bool(_) | Value::Int(_) => true,
            Value::String(s) => std::str::from_utf8(s).is_ok(),
            Value::Array(array) => array.iter().all(|(_, v)| plain(v)),
            _ => false,
        }
    }
    let preferences = match preferences {
        None => "\"\"".to_string(),
        Some(value) if plain(&value) => php_json(&super::privacy_export::value_json(&value)),
        Some(_) => return unsupported("persisted block editor preferences with floats or objects"),
    };
    admin.scripts.add_inline_script(
        "wp-preferences",
        &format!(
            "( function() {{\n\t\t\t\tvar serverData = {preferences};\n\t\t\t\tvar userId = \"{uid}\";\n\t\t\t\tvar persistenceLayer = wp.preferencesPersistence.__unstableCreatePersistenceLayer( serverData, userId );\n\t\t\t\tvar preferencesStore = wp.preferences.store;\n\t\t\t\twp.data.dispatch( preferencesStore ).setPersistenceLayer( persistenceLayer );\n\t\t\t}} ) ();"
        ),
        true,
    );
    admin.scripts.add_inline_script(
        "wp-data",
        &format!(
            "( function() {{\n\tvar userId = {uid};\n\tvar storageKey = \"WP_DATA_USER_\" + userId;\n\twp.data\n\t\t.use( wp.data.plugins.persistence, {{ storageKey: storageKey }} );\n}} )();"
        ),
        true,
    );
    let timezone = lossy(&option_bytes(ctx, "timezone_string")?);
    let abbr = if timezone.is_empty() {
        String::new()
    } else {
        use chrono_tz::OffsetName as _;
        let tz: chrono_tz::Tz = timezone
            .parse()
            .map_err(|_| "unknown timezone_string".to_string())?;
        let now = chrono::DateTime::from_timestamp(ctx.now(), 0)
            .ok_or("timestamp out of range")?
            .with_timezone(&tz);
        let abbr = now.offset().abbreviation().unwrap_or_default().to_string();
        if abbr.is_empty() || abbr.starts_with(['+', '-']) {
            return unsupported("numeric time zone abbreviations");
        }
        abbr
    };
    let gmt_offset = option(ctx, "gmt_offset")?;
    let offset_text = match &gmt_offset {
        Value::String(s) => lossy(s),
        Value::Int(n) => n.to_string(),
        _ => return unsupported("non-scalar gmt_offset"),
    };
    let mut offset: f64 = offset_text.parse().unwrap_or(0.0);
    if !timezone.is_empty() {
        // wp_timezone_override_offset() on pre_option_gmt_offset: the zone's
        // current offset in hours, rounded to two places.
        use chrono::{Offset as _, TimeZone as _};
        let tz: chrono_tz::Tz = timezone
            .parse()
            .map_err(|_| "unknown timezone_string".to_string())?;
        let at = chrono::DateTime::from_timestamp(ctx.now(), 0).ok_or("timestamp out of range")?;
        let seconds = tz
            .offset_from_utc_datetime(&at.naive_utc())
            .fix()
            .local_minus_utc();
        offset = (f64::from(seconds) / 3600.0 * 100.0).round() / 100.0;
    }
    let offset_string = if offset.fract() == 0.0 {
        (offset as i64).to_string()
    } else {
        offset.to_string()
    };
    let (moment_js, date_js) = cached_moment_and_date_scripts(
        &loaded,
        locale,
        start_of_week,
        &time_format,
        &date_format,
        &timezone,
        &abbr,
        &offset_string,
        offset,
    );
    admin.scripts.add_inline_script("moment", &moment_js, true);
    admin.scripts.add_inline_script("wp-date", &date_js, true);
    // Dynamic site-dependent wp_default_scripts localizations.
    let site = lossy(&option_bytes(ctx, "siteurl")?);
    admin.scripts.localize_raw(
        "thickbox",
        "thickboxL10n",
        &format!(
            "{{\"next\":\"Next \\u003E\",\"prev\":\"\\u003C Prev\",\"image\":\"Image\",\"of\":\"of\",\"close\":\"Close\",\"noiframes\":\"This feature requires inline frames. You have iframes disabled or your browser does not support them.\",\"loadingAnimation\":\"{site}/wp-includes/js/thickbox/loadingAnimation.gif\"}}"
        ),
    );
    admin.scripts.localize_raw(
        "zxcvbn-async",
        "_zxcvbnSettings",
        &format!("{{\"src\":\"{site}/wp-includes/js/zxcvbn.min.js\"}}"),
    );
    // `(int) $_GET['user_id']`.
    let query = ctx
        .request_uri
        .split(|b| *b == b'?')
        .nth(1)
        .unwrap_or_default()
        .to_vec();
    let get_user_id = if query.is_empty() {
        0
    } else {
        wprs_php::functions::parse_str(&query)
            .and_then(|get| {
                get.get(&wprs_php::Key::from_bytes(b"user_id".to_vec()))
                    .cloned()
            })
            .map_or(0, |value| value.to_int())
    };
    let reset = nonce(ctx, &format!("reset-password-for-{get_user_id}"))?;
    admin.scripts.localize_raw(
        "user-profile",
        "userProfileL10n",
        &format!("{{\"user_id\":\"{get_user_id}\",\"nonce\":\"{reset}\"}}"),
    );
    admin.scripts.localize_raw(
        "wp-api-request",
        "wpApiSettings",
        &format!("{{\"root\":\"{rest}\",\"nonce\":\"{rest_nonce}\",\"versionString\":\"wp/v2/\"}}"),
    );
    Ok(())
}

/// Handles whose extra data this port does not produce; printing one is refused.
pub(crate) const UNPORTED_EXTRA: &[&str] = &[
    "comment-reply",
    "json2",
    "wp-embed",
    "wp-customize-widgets",
    "customize-loader",
    "jquery-ui-datepicker",
];

/// get_user_meta( $user_id, $key, true ).
pub(crate) fn user_meta(ctx: &mut Ctx, user_id: u64, meta_key: &str) -> Result<Option<Value>> {
    if meta_key
        .bytes()
        .any(|b| !(b.is_ascii_alphanumeric() || b == b'_' || b == b'-'))
    {
        return unsupported("user meta keys outside the safe subset");
    }
    let rows = wprs_query::cache::get_meta_values(
        ctx,
        wprs_cache::MetaGroup::User,
        user_id as i64,
        meta_key.as_bytes(),
    )
    .map_err(|e| e.to_string())?;
    Ok(rows.first().map(|v| wprs_php::storage::decode_stored(v)))
}

/// wp_count_comments()->moderated.
pub(crate) fn count_moderated(ctx: &mut Ctx, prefix: &str) -> Result<i64> {
    require_unhooked(ctx, "wp_count_comments")?;
    let sql = format!(
        "SELECT COUNT(*) FROM {prefix}comments WHERE comment_approved = '0' AND comment_type != 'note'"
    );
    wprs_query::cache::cached_comment_count(ctx, "pending_comments_non_note", &sql)
        .map_err(|e| e.to_string())
}

/// sanitize_url( get_rest_url() ): the rest_route query under plain
/// permalinks, /wp-json/ under pretty ones (after /index.php for index
/// permalinks, WP_Rewrite::using_index_permalinks()).
/// rest_url( $path ).
pub(crate) fn rest_url_path(ctx: &mut Ctx, path: &str) -> Result<String> {
    Ok(format!("{}{path}", rest_url(ctx)?))
}

fn rest_url(ctx: &mut Ctx) -> Result<String> {
    require_unhooked(ctx, "rest_url")?;
    require_unhooked(ctx, "rest_url_prefix")?;
    let permalinks = lossy(&option_bytes(ctx, "permalink_structure")?);
    let home = lossy(&option_bytes(ctx, "home")?);
    if permalinks.is_empty() {
        return Ok(format!("{home}/index.php?rest_route=/"));
    }
    if home
        .bytes()
        .any(|b| !(b.is_ascii_alphanumeric() || b":/.-_".contains(&b)))
    {
        return unsupported("REST URLs for home URLs needing sanitizing");
    }
    if permalinks.trim_start_matches('/').starts_with("index.php") {
        return Ok(format!("{home}/index.php/wp-json/"));
    }
    Ok(format!("{home}/wp-json/"))
}

/// wp_json_encode( $value ) with its default flags: `/` escaped and
/// non-ASCII as \u escapes.
pub(crate) fn wp_json_encode(value: &serde_json::Value) -> String {
    let encoded = serde_json::to_string(value).unwrap_or_default();
    let mut out = String::with_capacity(encoded.len());
    for c in encoded.chars() {
        match c {
            '/' => out.push_str("\\/"),
            c if !c.is_ascii() => {
                let mut units = [0u16; 2];
                for unit in c.encode_utf16(&mut units) {
                    out.push_str(&format!("\\u{unit:04x}"));
                }
            }
            c => out.push(c),
        }
    }
    out
}

/// wp_json_encode( $value, JSON_HEX_TAG | JSON_UNESCAPED_SLASHES ).
pub(crate) fn php_json(value: &serde_json::Value) -> String {
    let encoded = serde_json::to_string(value).unwrap_or_default();
    let mut out = String::with_capacity(encoded.len());
    for c in encoded.chars() {
        match c {
            '<' => out.push_str("\\u003C"),
            '>' => out.push_str("\\u003E"),
            c if !c.is_ascii() => {
                let mut units = [0u16; 2];
                for unit in c.encode_utf16(&mut units) {
                    out.push_str(&format!("\\u{unit:04x}"));
                }
            }
            c => out.push(c),
        }
    }
    out
}

/// wp_get_update_data()['counts'] from the stored update transients. wprs
/// never checks wordpress.org for updates (SPEC §6.21), so these are only
/// what the database already holds.
pub(crate) struct UpdateCounts {
    pub plugins: i64,
    pub themes: i64,
    pub total: i64,
}

pub(crate) fn update_counts(ctx: &mut Ctx, admin: &mut Admin) -> Result<UpdateCounts> {
    require_unhooked(ctx, "wp_get_update_data")?;
    let mut counts = UpdateCounts {
        plugins: 0,
        themes: 0,
        total: 0,
    };
    let response_count = |value: Value| -> Result<i64> {
        // Stored objects decode to their `__php_class` form (SPEC §5.3).
        let Some((_, properties)) = super::themes::stored_object(&value) else {
            return Ok(0);
        };
        match properties.get(&Key::from_bytes(b"response".to_vec())) {
            Some(Value::Array(a)) => Ok(a.iter().count() as i64),
            None | Some(Value::Null) | Some(Value::Bool(false)) => Ok(0),
            Some(_) => unsupported("non-array update responses"),
        }
    };
    let plugins = admin.can(ctx, "update_plugins")?;
    if plugins {
        let t =
            wprs_options::site_transients::get(ctx, "update_plugins").map_err(|e| e.to_string())?;
        counts.plugins = response_count(t)?;
    }
    let themes = admin.can(ctx, "update_themes")?;
    if themes {
        let t =
            wprs_options::site_transients::get(ctx, "update_themes").map_err(|e| e.to_string())?;
        counts.themes = response_count(t)?;
    }
    let core = admin.can(ctx, "update_core")?;
    if core {
        let t =
            wprs_options::site_transients::get(ctx, "update_core").map_err(|e| e.to_string())?;
        if let Some((_, properties)) = super::themes::stored_object(&t) {
            match properties.get(&Key::from_bytes(b"updates".to_vec())) {
                Some(Value::Array(a)) if a.is_empty() => {}
                None => {}
                Some(_) => return unsupported("stored core updates"),
            }
            match properties.get(&Key::from_bytes(b"translations".to_vec())) {
                Some(Value::Array(a)) if a.is_empty() => {}
                None => {}
                Some(_) => return unsupported("stored translation updates"),
            }
        }
    }
    if (core || plugins || themes) && counts.plugins + counts.themes == 0 {
        // wp_get_translation_updates() reads the same transients' translations.
        for name in ["update_plugins", "update_themes"] {
            let stored =
                wprs_options::site_transients::get(ctx, name).map_err(|e| e.to_string())?;
            if let Some((_, properties)) = super::themes::stored_object(&stored)
                && let Some(Value::Array(t)) =
                    properties.get(&Key::from_bytes(b"translations".to_vec()))
                && !t.is_empty()
            {
                return unsupported("stored translation updates");
            }
        }
    }
    counts.total = counts.plugins + counts.themes;
    Ok(counts)
}

/// The admin_head output, from the inline settings script to the viewport meta,
/// is written by [`header`].
pub(crate) fn header(ctx: &mut Ctx, admin: &mut Admin, menu_html: &str) -> Result<Vec<u8>> {
    for hook in [
        "admin_title",
        "admin_enqueue_scripts",
        "admin_print_styles",
        "admin_print_scripts",
        "admin_head",
        "in_admin_header",
        "admin_notices",
        "all_admin_notices",
        "admin_xml_ns",
        "language_attributes",
        "wp_admin_canonical_url",
        "removable_query_args",
        "admin_viewport_meta",
        "print_admin_styles",
        "print_head_scripts",
        "wp_auth_check_load",
        "screen_options_show_screen",
        "contextual_help",
        "contextual_help_list",
        "default_contextual_help",
        "screen_layout_columns",
        "parent_file",
        "submenu_file",
        "admin_menu",
        "adminmenu",
    ] {
        if !ctx.loaded_plugin_files.is_empty() && matches!(hook, "admin_head" | "admin_notices") {
            continue;
        }
        require_unhooked(ctx, hook)?;
    }
    if ctx
        .hooks()
        .has(
            &format!("admin_print_styles-{}", admin.hook_suffix),
            None,
            None,
        )
        .to_bool()
        || ctx
            .hooks()
            .has(
                &format!("admin_print_scripts-{}", admin.hook_suffix),
                None,
                None,
            )
            .to_bool()
        || ctx
            .hooks()
            .has(&format!("admin_head-{}", admin.hook_suffix), None, None)
            .to_bool()
    {
        return unsupported("screen-specific admin head callbacks");
    }
    let mut out = String::with_capacity(32 * 1024);
    let loaded = admin.locale(ctx)?;
    let is_rtl = loaded.wp_locale.is_rtl();
    let bcp47 = wprs_i18n::locale_to_bcp47(&loaded.locale);
    // admin_title.
    let raw_title = if loaded.locale == "en_US" {
        admin.title.clone()
    } else {
        tr_admin(&loaded, &admin.title)
    };
    let title = wprs_php::tags::strip_tags(raw_title.as_bytes());
    let blogname = lossy(&option_bytes(ctx, "blogname")?);
    let title = lossy(&title);
    let admin_title = if blogname == title {
        format!("{title} &#8212; WordPress")
    } else {
        let screen_title = match &admin.edit_title {
            Some(edit) if admin.screen.base == "post" && admin.screen_action != "add" => {
                tr_admin(&loaded, edit)
            }
            _ => title.clone(),
        };
        format!("{screen_title} &lsaquo; {blogname} &#8212; WordPress")
    };
    wp_user_settings(ctx, admin)?;
    // _wp_admin_html_begin().
    let charset = lossy(&option_bytes(ctx, "blog_charset")?);
    let html_lang_attrs = if is_rtl {
        format!("dir=\"rtl\" lang=\"{bcp47}\"")
    } else {
        format!("lang=\"{bcp47}\"")
    };
    out.push_str(&format!(
        "<!DOCTYPE html>\n<html class=\"wp-toolbar\"\n\t{html_lang_attrs}>\n<head>\n"
    ));
    out.push_str(&format!(
        "<meta http-equiv=\"Content-Type\" content=\"text/html; charset={charset}\" />\n"
    ));
    out.push_str(&format!(
        "<title>{}</title>\n",
        esc_html(ctx, admin_title.as_bytes())?
    ));
    admin.enqueue_style("colors")?;
    admin.enqueue_script("utils")?;
    admin.enqueue_script("svg-painter")?;
    let body_hook = body_hook_class(&admin.hook_suffix);
    let ajaxurl = lossy(&login::admin_url(ctx, "admin-ajax.php", "relative")?);
    let ajaxurl = esc_js(ctx, &ajaxurl)?;
    let screen_id = esc_js(ctx, &admin.screen.id.clone())?;
    let typenow = esc_js(ctx, &admin.screen.post_type.clone())?;
    let adminpage = esc_js(ctx, &body_hook)?;
    let thousands_sep = esc_js(ctx, &loaded.wp_locale.thousands_sep)?;
    let decimal_point = esc_js(ctx, &loaded.wp_locale.decimal_point)?;
    let is_rtl_num = if is_rtl { 1 } else { 0 };
    out.push_str(&format!("<script>\naddLoadEvent = function(func){{if(typeof jQuery!=='undefined')jQuery(function(){{func();}});else if(typeof wpOnload!=='function'){{wpOnload=func;}}else{{var oldonload=wpOnload;wpOnload=function(){{oldonload();func();}}}}}};\nvar ajaxurl = '{ajaxurl}',\n\tpagenow = '{screen_id}',\n\ttypenow = '{typenow}',\n\tadminpage = '{adminpage}',\n\tthousandsSeparator = '{thousands_sep}',\n\tdecimalPoint = '{decimal_point}',\n\tisRtl = {is_rtl_num};\n</script>\n"));
    admin_enqueue_scripts(ctx, admin)?;
    print_head(ctx, admin, &mut out)?;
    let scheme = admin_head_actions(ctx, admin, &mut out)?;
    // Body classes.
    let mut class = body_hook.clone();
    let settings_map = parse_user_settings(&admin.user_settings);
    if settings_map.get("mfold").is_some_and(|v| v == "f") {
        class.push_str(" folded");
    }
    if !settings_map
        .get("unfold")
        .is_some_and(|v| !v.is_empty() && v != "0")
    {
        class.push_str(" auto-fold");
    }
    class.push_str(" admin-bar");
    if !admin.screen.post_type.is_empty() {
        class.push_str(&format!(" post-type-{}", admin.screen.post_type));
    }
    if !admin.screen.taxonomy.is_empty() {
        class.push_str(&format!(" taxonomy-{}", admin.screen.taxonomy));
    }
    class.push_str(" branch-7-1 version-7-1-4");
    let color = scheme.name;
    class.push_str(&format!(
        " admin-color-{}",
        sanitize_html_class(ctx, color.as_bytes(), "modern")?
    ));
    if is_rtl {
        class.push_str(" rtl");
    }
    let locale_slug = loaded.locale.to_ascii_lowercase().replace('_', "-");
    class.push_str(&format!(" locale-{locale_slug}"));
    if ctx.theme_state().mobile {
        class.push_str(" mobile");
    }
    class.push_str(" no-customize-support svg");
    if admin.screen.is_block_editor() {
        class.push_str(" block-editor-page wp-embed-responsive");
    }
    let template = option_bytes(ctx, "template")?;
    let stylesheet = option_bytes(ctx, "stylesheet")?;
    class.push_str(&format!(
        " wp-theme-{}",
        sanitize_html_class(ctx, &template, "")?
    ));
    if template != stylesheet {
        return unsupported("child theme body classes");
    }
    let theme_classes = theme_body_classes(ctx)?;
    let body_classes = format!("{theme_classes}{} {class}", admin.admin_body_class);
    let body_classes = body_classes.trim_start();
    out.push_str(&format!(
        "</head>\n<body class=\"wp-admin wp-core-ui no-js {}\">\n<script>\n\tdocument.body.className = document.body.className.replace('no-js','js');\n</script>\n\n",
        esc_attr(ctx, body_classes.as_bytes())?
    ));
    if admin.can(ctx, "customize")? {
        out.push_str(CUSTOMIZE_SUPPORT_SCRIPT);
    }
    out.push_str("\n<div id=\"wpwrap\">\n");
    out.push_str(menu_html);
    out.push_str("<div id=\"wpcontent\">\n\n");
    let toolbar = wprs_theme::admin_bar::AdminToolbar {
        command_palette: admin.scripts.queue.iter().any(|h| h == "wp-core-commands"),
        update_count: update_counts(ctx, admin)?.total,
        edit_node: admin.toolbar_edit_node.clone(),
    };
    let bar = wprs_theme::admin_bar::render_admin(ctx, &toolbar).map_err(|e| e.to_string())?;
    out.push_str("\t\t");
    out.push_str(&lossy(&bar));
    out.push_str("\n\t\t\n<div id=\"wpbody\" role=\"main\">\n\n<div id=\"wpbody-content\">\n");
    admin.screen.set_parentage(&admin.parent_file);
    out.push_str(&screen_meta(ctx, admin)?);
    out.push_str(&admin_notices(ctx, admin)?);
    if !ctx.loaded_plugin_files.is_empty() && ctx.hooks().has("admin_notices", None, None).to_bool()
    {
        wprs_hooks::do_action(ctx, "admin_notices", &[]);
        out.push_str(&std::mem::take(&mut ctx.admin_plugin_notices));
    }
    if admin.screen.parent_file == "options-general.php" {
        out.push_str(&options_head(ctx, admin)?);
    }
    Ok(out.into_bytes())
}

/// Write-coherent cached wrapper around `wprs_theme::page::admin_font_faces`.
/// Eliminates per-request `theme.json` + style-variation JSON parsing on every
/// `wp-admin` page when `shared_cache` is active and font/theme hooks are unhooked.
pub(crate) fn admin_font_faces_cached(ctx: &mut Ctx) -> Result<Vec<u8>> {
    let cacheable = ctx.cache.shared_active()
        && !ctx.connection.is_dirty_session()
        && [
            "wp_theme_json_data_default",
            "wp_theme_json_data_blocks",
            "wp_theme_json_data_theme",
            "wp_theme_json_data_user",
            "wp_print_font_faces",
            "theme_file_uri",
            "stylesheet_directory_uri",
            "template_directory_uri",
            "site_url",
        ]
        .iter()
        .all(|h| !ctx.hooks().has(h, None, None).to_bool());
    let mask = SqlDepMask::single(SharedGroup::Options)
        .with(SharedGroup::Posts)
        .with(SharedGroup::Terms)
        .with(SharedGroup::ObjectTerms);
    let cache_key = if cacheable {
        let prefix = ctx.table_prefix();
        let classic = usize::from(wprs_theme::classic::loaded(ctx).is_some());
        let host = String::from_utf8_lossy(&ctx.request_host);
        let key = format!("admin_font_faces:{prefix}:{host}:{classic}");
        if let Some(hit) = ctx.cache.get_dep_derived::<Vec<u8>>(&key, mask) {
            return Ok((*hit).clone());
        }
        Some(key)
    } else {
        None
    };
    let stamp = cache_key.as_ref().and_then(|_| ctx.cache.dep_stamp(mask));
    let out = wprs_theme::page::admin_font_faces(ctx).map_err(|e| e.to_string())?;
    if let (Some(key), Some(expected)) = (cache_key, stamp)
        && !ctx.connection.is_dirty_session()
    {
        ctx.cache
            .set_dep_derived(key, Arc::new(out.clone()), expected);
    }
    Ok(out)
}

/// admin_print_styles and admin_print_scripts: the head's stylesheet and
/// script queues.
fn print_head(ctx: &mut Ctx, admin: &mut Admin, out: &mut String) -> Result<()> {
    let settings = wprs_scripts::script_concat_settings(ctx, true).map_err(|e| e.to_string())?;
    // admin_print_styles: print_admin_styles (20), then the font faces (50).
    let cap = if admin.screen.is_block_editor() {
        128 * 1024
    } else {
        32 * 1024
    };
    let mut buffer = Vec::with_capacity(cap);
    wprs_scripts::print_admin_styles(ctx, &mut admin.styles, &settings, &mut buffer)
        .map_err(|e| e.to_string())?;
    buffer.extend(admin_font_faces_cached(ctx)?);
    // admin_print_scripts-post.php / -post-new.php: wp_page_reload_on_back_button_js.
    if matches!(admin.hook_suffix.as_str(), "post.php" | "post-new.php") {
        buffer.extend_from_slice(b"\t<script>\n\t\tif ( typeof performance !== 'undefined' && performance.navigation && performance.navigation.type === 2 ) {\n\t\t\tdocument.location.reload( true );\n\t\t}\n\t</script>\n\t");
    }
    // admin_print_scripts-widgets.php: the core widgets' callbacks.
    if admin.widgets_screen {
        super::widgets_screen::admin_print_scripts(ctx, admin)?;
    }
    // admin_print_scripts: print_head_scripts (20). The emoji detection
    // script moves to admin_print_footer_scripts.
    wprs_scripts::wp_print_head_scripts(ctx, &mut admin.scripts, &settings, &mut buffer)
        .map_err(|e| e.to_string())?;
    push_lossy(out, &buffer);
    Ok(())
}

/// The core admin_head callbacks: wp_color_scheme_settings,
/// wp_admin_canonical_url, wp_site_icon, wp_admin_viewport_meta, then the
/// screen's own.
fn admin_head_actions(ctx: &mut Ctx, admin: &mut Admin, out: &mut String) -> Result<ColorScheme> {
    // admin_head: wp_color_scheme_settings, wp_admin_canonical_url,
    // wp_site_icon, wp_admin_viewport_meta.
    let scheme = color_scheme(ctx, admin.user_id)?;
    out.push_str(&format!(
        "<script>var _wpColorScheme = {{\"icons\":{{\"base\":\"{}\",\"focus\":\"{}\",\"current\":\"{}\"}}}};</script>\n",
        scheme.icons[0], scheme.icons[1], scheme.icons[2]
    ));
    let host = lossy(&ctx.request_host.clone());
    let uri = lossy(&ctx.request_uri.clone());
    // remove_query_arg( wp_removable_query_args(), $current_url ).
    let removable: Vec<(Vec<u8>, Value)> = admin
        .removable_query_args
        .unwrap_or(&REMOVABLE_QUERY_ARGS)
        .iter()
        .map(|k| (k.as_bytes().to_vec(), Value::Bool(false)))
        .collect();
    let current = format!("http://{host}{uri}");
    let filtered = if uri.contains('?') {
        wprs_formatting::query_arg::add_query_arg(ctx, &removable, current.as_bytes())
            .map_err(|e| e.to_string())?
    } else {
        current.into_bytes()
    };
    let canonical = esc_url(ctx, &filtered)?;
    out.push_str(&format!("\t<link id=\"wp-admin-canonical\" rel=\"canonical\" href=\"{canonical}\" />\n\t<script>\n\t\tif ( window.history.replaceState ) {{\n\t\t\twindow.history.replaceState( null, null, document.getElementById( 'wp-admin-canonical' ).href + window.location.hash );\n\t\t}}\n\t</script>\n"));
    if !matches!(
        option(ctx, "site_icon")?,
        Value::Int(0) | Value::Bool(false)
    ) && option_bytes(ctx, "site_icon")? != b"0"
        && !option_bytes(ctx, "site_icon")?.is_empty()
    {
        return unsupported("admin site icons");
    }
    out.push_str("\t<meta name=\"viewport\" content=\"width=device-width,initial-scale=1.0\">");
    out.push_str(&admin.admin_head);
    if !ctx.loaded_plugin_files.is_empty() && ctx.hooks().has("admin_head", None, None).to_bool() {
        wprs_hooks::do_action(ctx, "admin_head", &[]);
        out.push_str(&std::mem::take(&mut ctx.admin_plugin_head));
    }
    Ok(scheme)
}

/// apply_filters( 'admin_body_class', '' ).
fn theme_body_classes(ctx: &mut Ctx) -> Result<String> {
    // apply_filters( 'admin_body_class', '' ): a classic theme's callbacks
    // (registered before the screen's own, which admin_body_class holds).
    let mut theme_classes = String::new();
    if ctx.hooks().has("admin_body_class", None, None).to_bool() {
        if wprs_theme::classic::loaded(ctx).is_none() {
            return unsupported("admin_body_class callbacks");
        }
        let filtered =
            wprs_hooks::apply_filters(ctx, "admin_body_class", Value::String(Vec::new()), &[]);
        wprs_theme::classic::take_hook_error(ctx).map_err(|e| e.to_string())?;
        let Value::String(filtered) = filtered else {
            return unsupported("non-string admin_body_class results");
        };
        theme_classes = lossy(&filtered);
    }
    Ok(theme_classes)
}

/// iframe_header() (wp-admin/includes/template.php) for an IFRAME_REQUEST:
/// no admin bar, menu or notices, and `iframe` on the body.
pub(crate) fn iframe_header(ctx: &mut Ctx, admin: &mut Admin, title: &str) -> Result<Vec<u8>> {
    for hook in [
        "admin_xml_ns",
        "language_attributes",
        "admin_enqueue_scripts",
        "admin_print_styles",
        "admin_print_scripts",
        "admin_head",
        "admin_body_class",
        "wp_admin_canonical_url",
        "removable_query_args",
        "admin_viewport_meta",
        "print_admin_styles",
        "print_head_scripts",
        "show_admin_bar",
        "wp_auth_check_load",
    ] {
        require_unhooked(ctx, hook)?;
    }
    for prefix in ["admin_print_styles", "admin_print_scripts", "admin_head"] {
        if ctx
            .hooks()
            .has(&format!("{prefix}-{}", admin.hook_suffix), None, None)
            .to_bool()
        {
            return unsupported("screen-specific admin head callbacks");
        }
    }
    wp_user_settings(ctx, admin)?;
    let charset = lossy(&option_bytes(ctx, "blog_charset")?);
    let blogname = lossy(&option_bytes(ctx, "blogname")?);
    let mut out = String::new();
    out.push_str("<!DOCTYPE html>\n<html class=\"\"\n\tlang=\"en-US\">\n<head>\n");
    out.push_str(&format!(
        "<meta http-equiv=\"Content-Type\" content=\"text/html; charset={charset}\" />\n"
    ));
    out.push_str(&format!(
        "\t<title>{blogname} &rsaquo; {title} &#8212; WordPress</title>\n\t"
    ));
    admin.enqueue_style("colors")?;
    let body_hook = body_hook_class(&admin.hook_suffix);
    let ajaxurl = lossy(&login::admin_url(ctx, "admin-ajax.php", "relative")?);
    let ajaxurl = esc_js(ctx, &ajaxurl)?;
    let screen_id = esc_js(ctx, &admin.screen.id.clone())?;
    let typenow = esc_js(ctx, &admin.screen.post_type.clone())?;
    let adminpage = esc_js(ctx, &body_hook)?;
    out.push_str(&format!("<script>\naddLoadEvent = function(func){{if(typeof jQuery!=='undefined')jQuery(function(){{func();}});else if(typeof wpOnload!=='function'){{wpOnload=func;}}else{{var oldonload=wpOnload;wpOnload=function(){{oldonload();func();}}}}}};\nfunction tb_close(){{var win=window.dialogArguments||opener||parent||top;win.tb_remove();}}\nvar ajaxurl = '{ajaxurl}',\n\tpagenow = '{screen_id}',\n\ttypenow = '{typenow}',\n\tadminpage = '{adminpage}',\n\tthousandsSeparator = ',',\n\tdecimalPoint = '.',\n\tisRtl = 0;\n</script>\n\t"));
    admin_enqueue_scripts(ctx, admin)?;
    print_head(ctx, admin, &mut out)?;
    let scheme = admin_head_actions(ctx, admin, &mut out)?;
    let theme_classes = theme_body_classes(ctx)?;
    let color = sanitize_html_class(ctx, scheme.name.as_bytes(), "modern")?;
    let classes = format!(
        "{theme_classes}{} {body_hook} locale-en-us admin-color-{color}",
        admin.admin_body_class
    );
    out.push_str(&format!(
        "</head>\n\t<body class=\"wp-admin wp-core-ui no-js iframe {}\">\n<script>\n(function(){{\nvar c = document.body.className;\nc = c.replace(/no-js/, 'js');\ndocument.body.className = c;\n}})();\n</script>\n\t",
        esc_attr(ctx, classes.trim_start().as_bytes())?
    ));
    Ok(out.into_bytes())
}

/// iframe_footer(): the footer hooks run inside a hidden div.
pub(crate) fn iframe_footer(ctx: &mut Ctx, admin: &mut Admin) -> Result<Vec<u8>> {
    footer_hook_guards(ctx, admin)?;
    let mut out = String::from("\t<div class=\"hidden\">\n\t");
    footer_hooks(ctx, admin, &mut out)?;
    out.push_str("\t</div>\n<script>if(typeof wpOnload==='function')wpOnload();</script>\n</body>\n</html>\n\t");
    do_action(ctx, "shutdown", &[]);
    Ok(out.into_bytes())
}

/// wp_iframe( $content_func ) (wp-admin/includes/media.php): legacy media
/// upload popup wrapper.
pub(crate) fn wp_iframe(
    ctx: &mut Ctx,
    admin: &mut Admin,
    content_func: &str,
    body_id: Option<&str>,
    body_html: &str,
) -> Result<wprs_feeds::Response> {
    for hook in [
        "admin_xml_ns",
        "language_attributes",
        "admin_enqueue_scripts",
        "admin_print_styles-media-upload-popup",
        "admin_print_styles",
        "admin_print_scripts-media-upload-popup",
        "admin_print_scripts",
        "admin_head-media-upload-popup",
        "admin_head",
        "wp_admin_canonical_url",
        "removable_query_args",
        "admin_viewport_meta",
        "print_admin_styles",
        "print_head_scripts",
        "show_admin_bar",
        "wp_auth_check_load",
        "admin_print_footer_scripts",
    ] {
        require_unhooked(ctx, hook)?;
    }
    if ctx
        .hooks()
        .has(&format!("admin_head_{content_func}"), None, None)
        .to_bool()
    {
        return unsupported("media iframe head callbacks");
    }
    admin.drop_admin_bar(ctx);
    let charset = lossy(&option_bytes(ctx, "blog_charset")?);
    let html_type = lossy(&option_bytes(ctx, "html_type")?);
    let blogname = lossy(&option_bytes(ctx, "blogname")?);
    let mut out = String::new();
    out.push_str("<!DOCTYPE html>\n<html class=\"\"\n\tlang=\"en-US\">\n<head>\n");
    out.push_str(&format!(
        "<meta http-equiv=\"Content-Type\" content=\"text/html; charset={charset}\" />\n"
    ));
    out.push_str(&format!(
        "\t<title>{blogname} &rsaquo; Uploads &#8212; WordPress</title>\n\t"
    ));
    admin.enqueue_style("colors")?;
    if content_func.starts_with("media") {
        admin.enqueue_style("deprecated-media")?;
    }
    let ajaxurl = lossy(&login::admin_url(ctx, "admin-ajax.php", "relative")?);
    let ajaxurl = esc_js(ctx, &ajaxurl)?;
    out.push_str(&format!(
        "<script>\n\taddLoadEvent = function(func){{if(typeof jQuery!=='undefined')jQuery(function(){{func();}});else if(typeof wpOnload!=='function'){{wpOnload=func;}}else{{var oldonload=wpOnload;wpOnload=function(){{oldonload();func();}}}}}};\n\tvar ajaxurl = '{ajaxurl}', pagenow = 'media-upload-popup', adminpage = 'media-upload-popup',\n\tisRtl = 0;\n\t</script>\n\t"
    ));
    admin_enqueue_scripts(ctx, admin)?;
    // IFRAME_REQUEST: wp_auth_check_load() returns early.
    admin.styles.queue.retain(|h| h != "wp-auth-check");
    admin.scripts.queue.retain(|h| h != "wp-auth-check");
    print_head(ctx, admin, &mut out)?;
    let scheme = admin_head_actions(ctx, admin, &mut out)?;
    let color = sanitize_html_class(ctx, scheme.name.as_bytes(), "modern")?;
    let body_id_attr = match body_id {
        Some(id) => format!(" id=\"{id}\""),
        None => String::new(),
    };
    out.push_str(&format!(
        "</head>\n\t<body{body_id_attr} class=\"wp-core-ui no-js admin-color-{color}\">\n\t<script>\n\tdocument.body.className = document.body.className.replace('no-js', 'js');\n\t</script>\n\t"
    ));
    out.push_str(body_html);
    footer_hooks(ctx, admin, &mut out)?;
    out.push_str(
        "\t<script>if(typeof wpOnload==='function')wpOnload();</script>\n\t</body>\n\t</html>\n\t",
    );
    do_action(ctx, "shutdown", &[]);
    let mut headers = vec![
        (
            "Content-Type".into(),
            format!("{html_type}; charset={charset}"),
        ),
        ("Expires".into(), "Wed, 11 Jan 1984 05:00:00 GMT".into()),
        (
            "Cache-Control".into(),
            "no-cache, must-revalidate, max-age=0, no-store, private".into(),
        ),
    ];
    headers.extend(admin.headers.clone());
    Ok(wprs_feeds::Response {
        status: 200,
        headers,
        body: out.into_bytes(),
    })
}

/// preg_replace( '/[^a-z0-9_-]+/i', '-', $hook_suffix ).
fn body_hook_class(hook_suffix: &str) -> String {
    let mut body_hook = String::new();
    for b in hook_suffix.bytes() {
        if b.is_ascii_alphanumeric() || b == b'_' || b == b'-' {
            body_hook.push(b as char);
        } else if !body_hook.ends_with('\u{0}') {
            body_hook.push('\u{0}');
        }
    }
    body_hook.replace('\u{0}', "-")
}

/// The admin color schemes register_admin_color_schemes() defines, with
/// their stylesheet URL path (None for 'fresh') and icon colors.
struct ColorScheme {
    name: String,
    url: Option<&'static str>,
    icons: [&'static str; 3],
}

fn color_scheme(ctx: &mut Ctx, user_id: u64) -> Result<ColorScheme> {
    let schemes: [(&str, Option<&str>, [&str; 3]); 10] = [
        ("modern", Some("modern"), ["#f3f1f1", "#fff", "#fff"]),
        ("fresh", None, ["#a7aaad", "#72aee6", "#fff"]),
        ("light", Some("light"), ["#999", "#ccc", "#ccc"]),
        ("blue", Some("blue"), ["#e5f8ff", "#fff", "#fff"]),
        ("midnight", Some("midnight"), ["#f1f2f3", "#fff", "#fff"]),
        ("sunrise", Some("sunrise"), ["#f3f1f1", "#fff", "#fff"]),
        ("ectoplasm", Some("ectoplasm"), ["#ece6f6", "#fff", "#fff"]),
        ("ocean", Some("ocean"), ["#f2fcff", "#fff", "#fff"]),
        ("coffee", Some("coffee"), ["#f3f2f1", "#fff", "#fff"]),
        ("dark", Some("dark"), ["#f0f0f1", "#fff", "#fff"]),
    ];
    let chosen = match user_option(ctx, user_id, "admin_color")? {
        Value::String(s) => lossy(&s),
        _ => String::new(),
    };
    let found = schemes.iter().find(|(name, _, _)| *name == chosen);
    let (name, url, icons) = match found {
        Some(s) => *s,
        None => schemes[0],
    };
    if name != "modern" && name != "fresh" {
        return unsupported("verified color schemes other than modern and fresh");
    }
    Ok(ColorScheme {
        // The body class uses the stored value, not the fallback.
        name: if chosen.is_empty() {
            String::new()
        } else {
            chosen
        },
        url,
        icons,
    })
}

/// admin_enqueue_scripts and the queue state its callbacks leave.
fn admin_enqueue_scripts(ctx: &mut Ctx, admin: &mut Admin) -> Result<()> {
    // Default callbacks in registration order: wp_auth_check_load,
    // _wp_customize_loader_settings, wp_localize_jquery_ui_datepicker (1000),
    // wp_common_block_scripts_and_styles, wp_enqueue_command_palette_assets,
    // wp_enqueue_view_transitions_admin_css, wp_enqueue_admin_bar_header_styles,
    // wp_enqueue_emoji_styles, WP_Internal_Pointers::enqueue_scripts.
    let hidden = [
        "update",
        "update-network",
        "update-core",
        "update-core-network",
        "upgrade",
        "upgrade-network",
        "network",
    ];
    if !hidden.contains(&admin.screen.id.as_str()) {
        admin.enqueue_style("wp-auth-check")?;
        admin.enqueue_script("wp-auth-check")?;
    }
    // wp_common_block_scripts_and_styles: on the block editor screen,
    // wp-block-library and the enqueue_block_assets callbacks.
    if admin.screen.is_block_editor() {
        admin.enqueue_style("wp-block-library")?;
        // current_theme_supports( 'wp-block-styles' ); separate core block
        // assets never load in the admin.
        if wprs_theme::theme_info::current_theme_supports(ctx, "wp-block-styles")
            .map_err(|e| e.to_string())?
        {
            admin.enqueue_style("wp-block-library-theme")?;
        }
        let empty = |kind| wprs_scripts::Dependencies::new(kind, "", "", &[]);
        let (mut scripts, mut styles) = (
            std::mem::replace(&mut admin.scripts, empty(wprs_scripts::Kind::Scripts)),
            std::mem::replace(&mut admin.styles, empty(wprs_scripts::Kind::Styles)),
        );
        let result = super::iframe_assets::enqueue_block_assets(ctx, &mut scripts, &mut styles);
        (admin.scripts, admin.styles) = (scripts, styles);
        result?;
    } else if admin.screen.base == "post" && admin.screen.post_type != "attachment" {
        // The classic editor screen returns early (not the block editor);
        // only the attachment screen is ported.
        return unsupported("classic editor screens");
    }
    // wp_enqueue_command_palette_assets.
    let commands = super::menu::command_palette_settings(ctx, admin)?;
    admin.enqueue_script("wp-commands")?;
    admin.enqueue_style("wp-commands")?;
    admin.enqueue_script("wp-core-commands")?;
    admin.scripts.add_inline_script(
        "wp-core-commands",
        &format!("wp.coreCommands.initializeCommandPalette( {commands} );"),
        true,
    );
    // wp_enqueue_view_transitions_admin_css.
    admin.styles.add(Dependency::new(
        "wp-view-transitions-admin",
        None,
        &[],
        Ver::Default,
        false,
    ));
    admin.styles.add_inline_style(
        "wp-view-transitions-admin",
        "/*! This file is auto-generated */\n@media (prefers-reduced-motion:no-preference){@view-transition{navigation:auto}#adminmenu>.menu-top{view-transition-name:attr(id type(<custom-ident>),none)}}",
    );
    admin.enqueue_style("wp-view-transitions-admin")?;
    // wp_enqueue_admin_bar_header_styles: the inline print style.
    admin.styles.add_inline_style(
        "admin-bar",
        "@media print { #wpadminbar { display:none; } }",
    );
    // wp_enqueue_emoji_styles.
    admin.styles.add(Dependency::new(
        "wp-emoji-styles",
        None,
        &[],
        Ver::Default,
        false,
    ));
    admin.styles.add_inline_style(
        "wp-emoji-styles",
        "\n\timg.wp-smiley, img.emoji {\n\t\tdisplay: inline !important;\n\t\tborder: none !important;\n\t\tbox-shadow: none !important;\n\t\theight: 1em !important;\n\t\twidth: 1em !important;\n\t\tmargin: 0 0.07em !important;\n\t\tvertical-align: -0.1em !important;\n\t\tbackground: none !important;\n\t\tpadding: 0 !important;\n\t}",
    );
    admin.enqueue_style("wp-emoji-styles")?;
    super::boot_pages::admin_enqueue_scripts(ctx, admin)?;
    // WP_Internal_Pointers::enqueue_scripts: core pointers exist only for
    // the dashboard and media screens of older releases.
    // wp_style_loader_src for 'colors'.
    let scheme = color_scheme(ctx, admin.user_id)?;
    let colors = match scheme.url {
        Some(dir) => {
            let url = login::admin_url(ctx, &format!("css/colors/{dir}/colors.min.css"), "admin")?;
            let url = login::add_query_arg(ctx, &[("ver", text(b"7.1.4"))], &url)?;
            lossy(&url)
        }
        None => String::new(),
    };
    admin.styles.set_bool_src("colors", colors);
    Ok(())
}

fn refuse_unported_extra(admin: &Admin) -> Result<()> {
    for handle in UNPORTED_EXTRA {
        if admin.scripts.queue.iter().any(|h| h == handle) {
            return unsupported(&format!("the {handle} script's localized data"));
        }
    }
    Ok(())
}

/// wp_user_settings(): sets the settings cookies unless the browser already
/// sent the stored value.
pub(crate) fn set_colors_style(ctx: &mut Ctx, admin: &mut Admin) -> Result<String> {
    let scheme = color_scheme(ctx, admin.user_id)?;
    let colors = match scheme.url {
        Some(dir) => {
            let url = login::admin_url(ctx, &format!("css/colors/{dir}/colors.min.css"), "admin")?;
            let url = login::add_query_arg(ctx, &[("ver", text(b"7.1.4"))], &url)?;
            lossy(&url)
        }
        None => String::new(),
    };
    admin.styles.set_bool_src("colors", colors);
    Ok(scheme.name)
}

pub(crate) fn wp_user_settings(ctx: &mut Ctx, admin: &mut Admin) -> Result<()> {
    let uid = admin.user_id;
    let stored = match user_option(ctx, uid, "user-settings")? {
        Value::String(s) => lossy(&s),
        Value::Bool(false) | Value::Null => String::new(),
        Value::Int(n) => n.to_string(),
        _ => return unsupported("non-string user settings"),
    };
    let name = format!("wp-settings-{uid}");
    let cookie = ctx
        .cookies
        .iter()
        .find(|(n, _)| n == name.as_bytes())
        .map(|(_, v)| v.clone());
    if let Some(cookie) = cookie {
        let cookie: String = lossy(&cookie)
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '=' | '&' | '_'))
            .collect();
        if cookie == stored {
            admin.user_settings = stored;
            return Ok(());
        }
        let last_saved = user_option(ctx, uid, "user-settings-time")?.to_int();
        let time_name = format!("wp-settings-time-{uid}");
        let current = ctx
            .cookies
            .iter()
            .find(|(n, _)| n == time_name.as_bytes())
            .map(|(_, v)| {
                let digits: String = lossy(v).chars().filter(char::is_ascii_digit).collect();
                // (int) of a digit string: PHP saturates at PHP_INT_MAX.
                digits
                    .parse::<i64>()
                    .unwrap_or(if digits.is_empty() { 0 } else { i64::MAX })
            })
            .unwrap_or(0);
        // The cookie is newer than the saved value: update the user option
        // and leave the cookie as-is ($_COOKIE keeps the browser's value).
        if current > last_saved {
            update_user_option(ctx, uid, "user-settings", &cookie)?;
            let saved_at = ctx.now() - 5;
            update_user_option(ctx, uid, "user-settings-time", &saved_at.to_string())?;
            admin.user_settings = cookie;
            return Ok(());
        }
        // Otherwise the stored value wins and the cookies are reset below.
    }
    let now = ctx.now();
    let expires = now + 31_536_000;
    let date = httpdate::fmt_http_date(
        std::time::UNIX_EPOCH + std::time::Duration::from_secs(u64::try_from(expires).unwrap_or(0)),
    );
    let settings_cookie = if stored.is_empty() {
        // PHP's setcookie() turns an empty value into a deletion.
        format!("{name}=deleted; expires=Thu, 01 Jan 1970 00:00:01 GMT; Max-Age=0; path=/")
    } else {
        format!(
            "{name}={}; expires={date}; Max-Age=31536000; path=/",
            wprs_scripts::rawurlencode(&stored)
        )
    };
    admin.headers.push(("Set-Cookie".into(), settings_cookie));
    admin.headers.push((
        "Set-Cookie".into(),
        format!("wp-settings-time-{uid}={now}; expires={date}; Max-Age=31536000; path=/"),
    ));
    admin.user_settings = stored;
    Ok(())
}

pub(crate) fn parse_user_settings(settings: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    if !settings.contains('=') || settings.starts_with('=') {
        return map;
    }
    for pair in settings.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            map.insert(k.to_string(), v.to_string());
        }
    }
    map
}

/// WP_Screen::render_screen_meta() for screens without screen options.
fn screen_meta(ctx: &mut Ctx, admin: &mut Admin) -> Result<String> {
    let loaded = admin.locale(ctx)?;
    let mut out = String::with_capacity(4096);
    let sidebar = admin.screen.get_help_sidebar();
    let help_class = if sidebar.is_empty() || sidebar == "0" {
        "hidden no-sidebar"
    } else {
        "hidden"
    };
    let help_tab_label = esc_attr(ctx, tr_admin(&loaded, "Contextual Help Tab").as_bytes())?;
    out.push_str(&format!("\t\t<div id=\"screen-meta\" class=\"metabox-prefs\">\n\n\t\t\t<div id=\"contextual-help-wrap\" class=\"{help_class}\" tabindex=\"-1\" aria-label=\"{help_tab_label}\">\n\t\t\t\t<div id=\"contextual-help-back\"></div>\n\t\t\t\t<div id=\"contextual-help-columns\">\n\t\t\t\t\t<div class=\"contextual-help-tabs\">\n\t\t\t\t\t\t<ul>\n\t\t\t\t\t\t"));
    let tabs: Vec<_> = admin
        .screen
        .get_help_tabs()
        .into_iter()
        .map(|tab| {
            let value = |key: &[u8]| lossy(&tab.get_bytes(key).unwrap().to_string_bytes());
            (value(b"id"), value(b"title"), value(b"content"))
        })
        .collect();
    for (i, (id, title, _)) in tabs.iter().enumerate() {
        let class = if i == 0 { " class=\"active\"" } else { "" };
        let link_id = esc_attr(ctx, format!("tab-link-{id}").as_bytes())?;
        let href = esc_url(ctx, format!("#tab-panel-{id}").as_bytes())?;
        let panel = esc_attr(ctx, format!("tab-panel-{id}").as_bytes())?;
        let title = esc_html(ctx, title.as_bytes())?;
        out.push_str(&format!("\n\t\t\t\t\t\t\t<li id=\"{link_id}\"{class}>\n\t\t\t\t\t\t\t\t<a href=\"{href}\" aria-controls=\"{panel}\">\n\t\t\t\t\t\t\t\t\t{title}\t\t\t\t\t\t\t\t</a>\n\t\t\t\t\t\t\t</li>\n\t\t\t\t\t\t\t"));
    }
    out.push_str("\t\t\t\t\t\t</ul>\n\t\t\t\t\t</div>\n\n\t\t\t\t\t");
    if !sidebar.is_empty() && sidebar != "0" {
        out.push_str(&format!(
            "\t\t\t\t\t<div class=\"contextual-help-sidebar\">\n\t\t\t\t\t\t{}\t\t\t\t\t</div>\n\t\t\t\t\t",
            sidebar
        ));
    }
    out.push_str("\n\t\t\t\t\t<div class=\"contextual-help-tabs-wrap\">\n\t\t\t\t\t\t");
    for (i, (id, _, content)) in tabs.iter().enumerate() {
        let classes = if i == 0 {
            "help-tab-content active"
        } else {
            "help-tab-content"
        };
        let panel = esc_attr(ctx, format!("tab-panel-{id}").as_bytes())?;
        out.push_str(&format!("\n\t\t\t\t\t\t\t<div id=\"{panel}\" class=\"{classes}\">\n\t\t\t\t\t\t\t\t{content}\t\t\t\t\t\t\t</div>\n\t\t\t\t\t\t\t"));
    }
    out.push_str("\t\t\t\t\t</div>\n\t\t\t\t</div>\n\t\t\t</div>\n\t\t");
    let show_options = admin.pagenow == "index.php" || admin.screen.options.is_some();
    if show_options {
        let prefs = match admin.screen.options.clone() {
            Some(prefs) => prefs,
            None => super::dashboard::screen_options(ctx, admin)?,
        };
        let nonce = nonce(ctx, "screen-options-nonce")?;
        let opts_tab_label = esc_attr(ctx, tr_admin(&loaded, "Screen Options Tab").as_bytes())?;
        out.push_str(&format!("<div id=\"screen-options-wrap\" class=\"hidden\" tabindex=\"-1\" aria-label=\"{opts_tab_label}\">\n<form id='adv-settings' method='post'>\n{prefs}\n<input type=\"hidden\" id=\"screenoptionnonce\" name=\"screenoptionnonce\" value=\"{nonce}\" />\n</form>\n</div>"));
    }
    out.push_str("\t\t</div>\n\t\t");
    if tabs.is_empty() && !show_options {
        return Ok(out);
    }
    out.push_str("\t\t<div id=\"screen-meta-links\">\n\t\t\t\t\t");
    if show_options {
        let opts_btn = tr_admin(&loaded, "Screen Options");
        out.push_str(&format!("<div id=\"screen-options-link-wrap\" class=\"hide-if-no-js screen-meta-toggle\">\n\t\t\t<button type=\"button\" id=\"show-settings-link\" class=\"button button-compact show-settings\" aria-controls=\"screen-options-wrap\" aria-expanded=\"false\">{opts_btn}</button>\n\t\t\t</div>\n\t\t\t\t\t\t"));
    }
    if !tabs.is_empty() {
        let help_btn = tr_admin(&loaded, "Help");
        out.push_str(&format!("<div id=\"contextual-help-link-wrap\" class=\"hide-if-no-js screen-meta-toggle\">\n\t\t\t<button type=\"button\" id=\"contextual-help-link\" class=\"button button-compact show-settings\" aria-controls=\"contextual-help-wrap\" aria-expanded=\"false\">{help_btn}</button>\n\t\t\t</div>\n\t\t"));
    }
    out.push_str("\t\t</div>\n\t\t");
    Ok(out)
}

/// options-head.php: settings_errors() with the errors this request added
/// (add_settings_error()), then those a settings form redirect left in the
/// settings_errors transient.
fn options_head(ctx: &mut Ctx, admin: &Admin) -> Result<String> {
    let mut entries: Vec<(Vec<u8>, Vec<u8>, Vec<u8>)> = admin
        .settings_errors
        .iter()
        .map(|(code, message, kind)| {
            (
                code.as_bytes().to_vec(),
                message.as_bytes().to_vec(),
                kind.as_bytes().to_vec(),
            )
        })
        .collect();
    if admin.settings_updated {
        let errors =
            wprs_options::transients::get(ctx, "settings_errors").map_err(|e| e.to_string())?;
        if errors.to_bool() {
            wprs_options::transients::delete(ctx, "settings_errors").map_err(|e| e.to_string())?;
            let Value::Array(errors) = errors else {
                return unsupported("non-array settings errors");
            };
            for (_, details) in errors.iter() {
                let Value::Array(details) = details else {
                    return unsupported("non-array settings error entries");
                };
                let get = |name: &str| match details
                    .get(&wprs_php::Key::from_bytes(name.as_bytes().to_vec()))
                {
                    Some(Value::String(s)) => Ok(s.clone()),
                    _ => Err(format!("settings error without a string {name}")),
                };
                entries.push((get("code")?, get("message")?, get("type")?));
            }
        }
    }
    let mut out = String::new();
    for (code, message, kind) in entries {
        let mut kind = lossy(&kind);
        if kind == "updated" {
            kind = "success".into();
        }
        if matches!(kind.as_str(), "error" | "success" | "warning" | "info") {
            kind = format!("notice-{kind}");
        }
        let code = esc_attr(ctx, &code)?;
        let kind = esc_attr(ctx, kind.as_bytes())?;
        let message = lossy(&message);
        out.push_str(&format!("<div id='setting-error-{code}' class='notice {kind} settings-error is-dismissible'> \n<p><strong>{message}</strong></p></div> \n"));
    }
    Ok(out)
}

/// admin_notices default callbacks.
fn admin_notices(ctx: &mut Ctx, admin: &mut Admin) -> Result<String> {
    let mut out = String::new();
    // update_nag: only with an available core update (none are stored).
    // default_password_nag.
    if admin.pagenow != "profile.php"
        && user_option(ctx, admin.user_id, "default_password_nag")?.to_bool()
    {
        let profile_url = format!(
            "{}#password",
            lossy(&login::admin_url(ctx, "profile.php", "admin")?)
        );
        let escaped_profile = esc_url(ctx, profile_url.as_bytes())?;
        out.push_str(&format!(
            "<div class=\"notice error default-password-nag\"><p><strong>Notice:</strong> You are using the auto-generated password for your account. Would you like to change it?</p><p><a href=\"{escaped_profile}\">Yes, take me to my profile page</a> | <a href=\"?default_password_nag=0\" id=\"default-password-nag-no\">No thanks, do not remind me again</a></p></div>"
        ));
    }
    // new_user_email_admin_notice: only on profile.php with ?updated=1.
    // deactivated_plugins_notice() in wp-admin/includes/plugin.php:2600-2628.
    if admin.pagenow != "plugins.php" && admin.can(ctx, "activate_plugins")? {
        let deactivated = option(ctx, "wp_force_deactivated_plugins")?;
        if matches!(deactivated, Value::Bool(false)) {
            wprs_options::update(
                ctx,
                "wp_force_deactivated_plugins",
                Value::Array(wprs_php::PhpArray::new()),
                &Value::Bool(false),
            )
            .map_err(|e| e.to_string())?;
        } else if deactivated.to_bool() {
            return unsupported("the deactivated plugins notice");
        }
    }
    // maintenance_nag: needs an update lock in the database.
    if option(ctx, "core_updater.lock")?.to_bool() {
        return unsupported("the maintenance nag");
    }
    // WP_Privacy_Policy_Content::notice: only on the privacy policy page editor.
    Ok(out)
}

/// admin-footer.php from the footer text to the closing body.
pub(crate) fn footer(ctx: &mut Ctx, admin: &mut Admin) -> Result<Vec<u8>> {
    footer_hook_guards(ctx, admin)?;
    let loaded = admin.locale(ctx)?;
    let cap = if admin.screen.is_block_editor() {
        768 * 1024
    } else {
        64 * 1024
    };
    let mut out = String::with_capacity(cap);
    let wp_url = tr_admin(&loaded, "https://wordpress.org/");
    let thankyou = tr_admin(
        &loaded,
        "Thank you for creating with <a href=\"%s\">WordPress</a>.",
    )
    .replacen("%s", &wp_url, 1);
    let version = tr_admin(&loaded, "Version %s").replacen("%s", "7.1.4", 1);
    out.push_str(&format!(
        "\n<div class=\"clear\"></div></div><!-- wpbody-content -->\n<div class=\"clear\"></div></div><!-- wpbody -->\n<div class=\"clear\"></div></div><!-- wpcontent -->\n\n<div id=\"wpfooter\" role=\"contentinfo\">\n\t\t<p id=\"footer-left\" class=\"alignleft\">\n\t\t<span id=\"footer-thankyou\">{thankyou}</span>\t</p>\n\t<p id=\"footer-upgrade\" class=\"alignright\">\n\t\t{version}\t</p>\n\t<div class=\"clear\"></div>\n</div>\n"
    ));
    footer_hooks(ctx, admin, &mut out)?;
    // compression_test() while can_compress_scripts is unset.
    let can_compress = wprs_options::site::get(ctx, "can_compress_scripts", Value::Bool(false))
        .map_err(|e| e.to_string())?;
    if can_compress == Value::Bool(false) {
        let nonce = nonce(ctx, "update_can_compress_scripts")?;
        out.push_str(&COMPRESSION_TEST.replace("{nonce}", &nonce));
    }
    out.push_str("\n<div class=\"clear\"></div></div><!-- wpwrap -->\n<script>if(typeof wpOnload==='function')wpOnload();</script>\n</body>\n</html>\n");
    do_action(ctx, "shutdown", &[]);
    Ok(out.into_bytes())
}

fn footer_hook_guards(ctx: &mut Ctx, admin: &Admin) -> Result<()> {
    for hook in [
        "in_admin_footer",
        "admin_footer_text",
        "update_footer",
        "admin_footer",
        "admin_print_footer_scripts",
        "wp_auth_check_same_domain",
        "login_url",
    ] {
        require_unhooked(ctx, hook)?;
    }
    if ctx
        .hooks()
        .has(
            &format!("admin_print_footer_scripts-{}", admin.hook_suffix),
            None,
            None,
        )
        .to_bool()
        || ctx
            .hooks()
            .has(&format!("admin_footer-{}", admin.hook_suffix), None, None)
            .to_bool()
    {
        return unsupported("screen-specific admin footer callbacks");
    }
    Ok(())
}

/// The admin_footer and admin_print_footer_scripts output shared by
/// admin-footer.php and iframe_footer().
fn footer_hooks(ctx: &mut Ctx, admin: &mut Admin, out: &mut String) -> Result<()> {
    out.push_str(&admin.admin_footer);
    // admin_footer: WP_List_Table::_js_vars for each Ajax list table.
    for _ in 0..admin.list_tables {
        out.push_str(&format!(
            "<script>list_args = {{\"class\":\"WP_Comments_List_Table\",\"screen\":{{\"id\":\"{0}\",\"base\":\"{0}\"}}}};</script>\n",
            admin.screen.id
        ));
    }
    // admin_footer: wp_print_media_templates (wp_enqueue_media()).
    if admin.media_templates {
        let deprecated = admin.media_deprecated;
        out.push_str(&super::media_enqueue::print_media_templates(
            ctx, deprecated,
        )?);
    }
    // admin_print_footer_scripts: wp_auth_check_html (5).
    if admin.styles.queue.iter().any(|h| h == "wp-auth-check") {
        let login_url = login::site_url(ctx, "wp-login.php", Some("login"))?;
        let host = lossy(&ctx.request_host.clone());
        let same = login_url.starts_with(format!("http://{host}").as_bytes());
        let class = if same { "hidden" } else { "hidden fallback" };
        out.push_str(&format!("\t<div id=\"wp-auth-check-wrap\" class=\"{class}\">\n\t<div id=\"wp-auth-check-bg\"></div>\n\t<div id=\"wp-auth-check\">\n\t<button type=\"button\" class=\"wp-auth-check-close button-link\"><span class=\"screen-reader-text\">\n\t\tClose dialog\t</span></button>\n\t\t\t"));
        if same {
            let locale = admin.locale(ctx)?.locale.clone();
            let src = login::add_query_arg(
                ctx,
                &[
                    ("interim-login", text(b"1")),
                    ("wp_lang", text(locale.as_bytes())),
                ],
                &login_url,
            )?;
            let src = esc_url(ctx, &src)?;
            out.push_str(&format!(
                "<div id=\"wp-auth-check-form\" class=\"loading\" data-src=\"{src}\"></div>\n\t\t\t"
            ));
        }
        let login_href = esc_url(ctx, &login_url)?;
        out.push_str(&format!("<div class=\"wp-auth-fallback\">\n\t\t<p><b class=\"wp-auth-fallback-expired\" tabindex=\"0\">Session expired</b></p>\n\t\t<p><a href=\"{login_href}\" target=\"_blank\">Please log in again.</a>\n\t\tThe login page will open in a new tab. After logging in you can close it and return to this page.</p>\n\t</div>\n\t</div>\n\t</div>\n\t"));
    }
    for handle in std::mem::take(&mut admin.body_scripts) {
        admin.enqueue_script(handle)?;
    }
    // _WP_Editors::enqueue_scripts (admin_print_footer_scripts, 1) for
    // quicktags-only editors.
    if !admin.quicktags_editors.is_empty() {
        admin.enqueue_script("quicktags")?;
        admin.enqueue_script("wplink")?;
        admin.enqueue_script("jquery-ui-autocomplete")?;
    }
    let settings = wprs_scripts::script_concat_settings(ctx, true).map_err(|e| e.to_string())?;
    // WP_Script_Modules::print_import_map (9), then the enqueued modules
    // and their preloads (10).
    let site = lossy(&option_bytes(ctx, "siteurl")?);
    let map = wprs_scripts::modules::print_import_map(ctx, &admin.modules, &admin.scripts, &site)
        .map_err(|e| e.to_string())?;
    push_lossy(out, &map);
    let printed = wprs_scripts::modules::print_enqueued(ctx, &mut admin.modules, &site)
        .map_err(|e| e.to_string())?;
    push_lossy(out, &printed);
    let module_data = wprs_scripts::modules::print_data(ctx, &mut admin.modules, &admin.scripts)
        .map_err(|e| e.to_string())?;
    push_lossy(out, &module_data);
    // _wp_footer_scripts (10): late styles, then the footer scripts.
    let buf_cap = if admin.screen.is_block_editor() {
        768 * 1024
    } else {
        64 * 1024
    };
    let mut buffer = Vec::with_capacity(buf_cap);
    refuse_unported_extra(admin)?;
    for handle in admin.scripts.closure(&admin.scripts.queue.clone()) {
        if UNPORTED_EXTRA.contains(&handle.as_str()) {
            return unsupported(&format!("the {handle} script's localized data"));
        }
    }
    wprs_scripts::print_late_styles(ctx, &mut admin.styles, &settings, &mut buffer)
        .map_err(|e| e.to_string())?;
    wprs_scripts::print_footer_scripts(ctx, &mut admin.scripts, &settings, &mut buffer)
        .map_err(|e| e.to_string())?;
    push_lossy(out, &buffer);
    out.push_str(&admin.footer_scripts);
    // _print_emoji_detection_script and print_a11y_script_module_html (priority 20).
    if admin.emoji_detection {
        let emoji = wprs_theme::page::emoji_detection_script(ctx).map_err(|e| e.to_string())?;
        push_lossy(out, &emoji);
    }
    out.push_str(wprs_scripts::modules::print_a11y_html(&admin.modules));
    // _WP_Editors::print_default_editor_scripts (45), with wp_link_dialog.
    if admin.default_editor {
        if admin.editor_used {
            return unsupported("wp_editor() with the default editor scripts");
        }
        require_unhooked(ctx, "print_default_editor_scripts")?;
        if super::edit_form_blocks::user_can_richedit(ctx, admin)? {
            // _WP_Editors::default_settings() and _parse_init(), the
            // tinyMCEPreInit settings, then print_tinymce_scripts() with
            // wp_mce_translation() (en_US, no TinyMCE filters).
            for hook in [
                "tiny_mce_before_init",
                "teeny_mce_before_init",
                "tiny_mce_plugins",
                "wp_mce_translation",
                "mce_external_languages",
                "mce_external_plugins",
                "mce_css",
                "includes_url",
                "script_loader_src",
            ] {
                require_unhooked(ctx, hook)?;
            }
            match option(ctx, "WPLANG")? {
                Value::Bool(false) => (),
                Value::String(s) if s.is_empty() || s == b"en_US" => (),
                _ => return unsupported("TinyMCE translations for a non-English locale"),
            }
            if admin.scripts.done.iter().any(|h| h == "wp-tinymce") {
                return unsupported("TinyMCE scripts printed earlier");
            }
            let site = lossy(&option_bytes(ctx, "siteurl")?);
            let mut editor = DEFAULT_EDITOR_RICHEDIT.replace("{site}", &site);
            // wp_register_tinymce_scripts: with compressed scripts
            // (can_compress_scripts, concatenation on in the admin) the
            // single wp-tinymce.js replaces the root and compat3x pair.
            let concat =
                wprs_scripts::script_concat_settings(ctx, true).map_err(|e| e.to_string())?;
            if concat.compress_scripts && concat.concatenate_scripts {
                let pair = format!(
                    "<script id=\"wp-tinymce-root-js\" src=\"{site}/wp-includes/js/tinymce/tinymce.min.js?ver=49110-20250317\"></script>\n<script id=\"wp-tinymce-js\" src=\"{site}/wp-includes/js/tinymce/plugins/compat3x/plugin.min.js?ver=49110-20250317\"></script>"
                );
                if !editor.contains(&pair) {
                    return Err("TinyMCE script pair missing from the editor template".into());
                }
                editor = editor.replace(
                    &pair,
                    &format!("<script id=\"wp-tinymce-js\" src=\"{site}/wp-includes/js/tinymce/wp-tinymce.js?ver=49110-20250317\"></script>"),
                );
            }
            out.push_str(&editor);
            let linking = nonce(ctx, "internal-linking")?;
            out.push_str(
                &super::dashboard::LINK_DIALOG
                    .trim_start_matches('\t')
                    .replace("{nonce:internal-linking}", &linking),
            );
        } else {
            out.push_str("\t\t<script>\n\t\twindow.wp = window.wp || {};\n\t\twindow.wp.editor = window.wp.editor || {};\n\t\twindow.wp.editor.getDefaultSettings = function() {\n\t\t\treturn {\n\t\t\t\ttinymce: {},\n\t\t\t\tquicktags: {\n\t\t\t\t\tbuttons: 'strong,em,link,ul,ol,li,code'\n\t\t\t\t}\n\t\t\t};\n\t\t};\n\n\t\t\t\t</script>\n");
            let linking = nonce(ctx, "internal-linking")?;
            out.push_str(
                &super::dashboard::LINK_DIALOG.replace("{nonce:internal-linking}", &linking),
            );
        }
    }
    // _WP_Editors::editor_js and wp_link_dialog (priority 50).
    if admin.editor_used {
        let site = lossy(&option_bytes(ctx, "siteurl")?);
        let mut editor_js = super::dashboard::EDITOR_JS.replace("{site}", &site);
        if !admin.quicktags_editors.is_empty() {
            let init: Vec<String> = admin
                .quicktags_editors
                .iter()
                .map(|id| format!("'{id}':{{id:\"{id}\",buttons:\"strong,em,link,block,del,ins,img,ul,ol,li,code,close\"}}"))
                .collect();
            editor_js = editor_js.replacen(
                "qtInit: {'replycontent':{id:\"replycontent\",buttons:\"strong,em,link,block,del,ins,img,ul,ol,li,code,close\"}},",
                &format!("qtInit: {{{}}},", init.join(",")),
                1,
            );
        }
        out.push_str(&editor_js);
        let linking = nonce(ctx, "internal-linking")?;
        out.push_str(&super::dashboard::LINK_DIALOG.replace("{nonce:internal-linking}", &linking));
    }
    // admin_footer-{$hook_suffix}.
    out.push_str(&std::mem::take(&mut admin.screen_footer));
    Ok(())
}

/// print_default_editor_scripts() for a rich-editing browser (en_US).
const DEFAULT_EDITOR_RICHEDIT: &str = include_str!("templates/default_editor_richedit.html");

/// The response headers admin.php and its admin_init callbacks send.
/// wp_removable_query_args().
pub(crate) const REMOVABLE_QUERY_ARGS: [&str; 28] = [
    "activate",
    "activated",
    "admin_email_remind_later",
    "approved",
    "core-major-auto-updates-saved",
    "deactivate",
    "delete_count",
    "deleted",
    "disabled",
    "doing_wp_cron",
    "enabled",
    "error",
    "hotkeys_highlight_first",
    "hotkeys_highlight_last",
    "ids",
    "locked",
    "message",
    "same",
    "saved",
    "settings-updated",
    "skipped",
    "spammed",
    "trashed",
    "unspammed",
    "untrashed",
    "update",
    "updated",
    "wp-post-new-reload",
];

pub(crate) fn response_headers(ctx: &mut Ctx, admin: &Admin) -> Result<Vec<(String, String)>> {
    require_unhooked(ctx, "admin_referrer_policy")?;
    let charset = lossy(&option_bytes(ctx, "blog_charset")?);
    let html_type = lossy(&option_bytes(ctx, "html_type")?);
    let mut headers = vec![
        ("Expires".into(), "Wed, 11 Jan 1984 05:00:00 GMT".into()),
        (
            "Cache-Control".into(),
            "no-cache, must-revalidate, max-age=0, no-store, private".into(),
        ),
        (
            "Referrer-Policy".into(),
            "strict-origin-when-cross-origin".into(),
        ),
        ("X-Frame-Options".into(), "SAMEORIGIN".into()),
        (
            "Content-Security-Policy".into(),
            "frame-ancestors 'self';".into(),
        ),
        (
            "Content-Type".into(),
            format!("{html_type}; charset={charset}"),
        ),
    ];
    headers.extend(admin.headers.iter().cloned());
    Ok(headers)
}

const CUSTOMIZE_SUPPORT_SCRIPT: &str = "<script>\n\t\t(function() {\n\t\t\tvar request, b = document.body, c = 'className', cs = 'customize-support', rcs = new RegExp('(^|\\\\s+)(no-)?'+cs+'(\\\\s+|$)');\n\n\t\t\t\trequest = true;\n\t\n\t\t\tb[c] = b[c].replace( rcs, ' ' );\n\t\t\t// The customizer requires postMessage and CORS (if the site is cross domain).\n\t\t\tb[c] += ( window.postMessage && request ? ' ' : ' no-' ) + cs;\n\t\t}());\n\t\n//# sourceURL=wp_customize_support_script\n</script>\n";

const COMPRESSION_TEST: &str = "\t<script>\n\tvar compressionNonce = \"{nonce}\";\n\tvar testCompression = {\n\t\tget : function(test) {\n\t\t\tvar x;\n\t\t\tif ( window.XMLHttpRequest ) {\n\t\t\t\tx = new XMLHttpRequest();\n\t\t\t} else {\n\t\t\t\ttry{x=new ActiveXObject('Msxml2.XMLHTTP');}catch(e){try{x=new ActiveXObject('Microsoft.XMLHTTP');}catch(e){};}\n\t\t\t}\n\n\t\t\tif (x) {\n\t\t\t\tx.onreadystatechange = function() {\n\t\t\t\t\tvar r, h;\n\t\t\t\t\tif ( x.readyState == 4 ) {\n\t\t\t\t\t\tr = x.responseText.substr(0, 18);\n\t\t\t\t\t\th = x.getResponseHeader('Content-Encoding');\n\t\t\t\t\t\ttestCompression.check(r, h, test);\n\t\t\t\t\t}\n\t\t\t\t};\n\n\t\t\t\tx.open('GET', ajaxurl + '?action=wp-compression-test&test='+test+'&_ajax_nonce='+compressionNonce+'&'+(new Date()).getTime(), true);\n\t\t\t\tx.send('');\n\t\t\t}\n\t\t},\n\n\t\tcheck : function(r, h, test) {\n\t\t\tif ( ! r && ! test )\n\t\t\t\tthis.get(1);\n\n\t\t\tif ( 1 == test ) {\n\t\t\t\tif ( h && ( h.match(/deflate/i) || h.match(/gzip/i) ) )\n\t\t\t\t\tthis.get('no');\n\t\t\t\telse\n\t\t\t\t\tthis.get(2);\n\n\t\t\t\treturn;\n\t\t\t}\n\n\t\t\tif ( 2 == test ) {\n\t\t\t\tif ( '\"wpCompressionTest' === r )\n\t\t\t\t\tthis.get('yes');\n\t\t\t\telse\n\t\t\t\t\tthis.get('no');\n\t\t\t}\n\t\t}\n\t};\n\ttestCompression.check();\n\t</script>\n";
