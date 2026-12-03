//! Classic-style themes compiled into the server (SPEC §8.3, ADR 0014).
//!
//! A classic theme is a Rust crate that implements [`Theme`]: `setup` is its
//! `functions.php`, and its templates are Rust functions registered under the
//! file names WordPress would look up (`single` is `single.php`,
//! `template-parts/content/content` is `template-parts/content/content.php`).
//! Lookup, loading and output buffering follow `template.php` and
//! `template-loader.php`; child themes resolve child first, then parent.
//!
//! The paths passed to hooks (`{type}_template`, `template_include`,
//! `wp_before_load_template`, ...) are the paths the template files would have
//! under ABSPATH; no file is read from them.
pub mod comment_template;
pub mod comment_walker;
pub mod conditional;
pub mod datetime;
pub mod general;
pub mod head;
pub mod hierarchy;
pub mod html;
pub mod legacy_widgets;
pub mod media_widgets;
pub mod menus;
pub mod mods;
pub mod nav_menu;
pub mod page_list;
pub mod pages;
pub mod post;
pub mod post_template;
pub mod site;
pub mod supports;
pub mod tags;
pub mod widget_extras;
pub mod widget_forms;
pub mod widgets;

use crate::{ThemeContext, ThemeError};
use wprs_hooks::do_action;
use wprs_php::{PhpArray, Value};

/// A template function: the body of one PHP template file. `args` is the
/// `$args` array passed to `load_template()` (empty for hierarchy templates).
pub type TemplateFn<C> = fn(&mut C, &PhpArray) -> Result<(), ThemeError>;

/// The template files a theme provides, keyed by their path relative to the
/// theme directory.
pub struct Templates<C> {
    entries: Vec<(String, TemplateFn<C>)>,
}

impl<C> Default for Templates<C> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
        }
    }
}

impl<C> Templates<C> {
    /// Registers `{name}.php`. A later registration of the same name replaces
    /// the earlier one.
    pub fn add(&mut self, name: &str, template: TemplateFn<C>) -> &mut Self {
        let file = format!("{name}.php");
        match self.entries.iter_mut().find(|(known, _)| *known == file) {
            Some(entry) => entry.1 = template,
            None => self.entries.push((file, template)),
        }
        self
    }

    /// The template registered for a relative file name (`single.php`).
    pub fn get(&self, file: &[u8]) -> Option<TemplateFn<C>> {
        self.entries
            .iter()
            .find(|(known, _)| known.as_bytes() == file)
            .map(|(_, template)| *template)
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|(name, _)| name.as_str())
    }
}

/// A compiled classic-style theme.
pub trait Theme<C: ThemeContext>: Send + Sync {
    /// The theme directory name (`get_stylesheet()` when active).
    fn stylesheet(&self) -> &'static str;
    /// The unchanged style.css. Its `Template:` header names the parent of a
    /// child theme.
    fn style_css(&self) -> &'static str;
    /// The theme's theme.json, when it has one. Hybrid classic themes with
    /// theme.json are not ported yet and refuse to load.
    fn theme_json(&self) -> Option<&'static str> {
        None
    }
    /// The template files of this theme (not its parent's).
    fn templates(&self, templates: &mut Templates<C>);
    /// Every file and directory the theme ships, relative to its directory:
    /// what file_exists() finds. Entries that are not registered templates
    /// are located but cannot be included.
    fn files(&self) -> &'static [&'static str] {
        &[]
    }
    /// functions.php: runs once per request before `after_setup_theme`.
    fn setup(&self, ctx: &mut C) -> Result<(), ThemeError>;
    /// The contents of a theme file core reads with file_get_contents()
    /// (the add_editor_style() sheets), relative to the theme directory.
    fn file_contents(&self, _path: &str) -> Option<&'static str> {
        None
    }
}

/// The active classic theme and its parent (the same theme when it is not a
/// child theme).
pub struct Active<C: 'static> {
    pub stylesheet: &'static dyn Theme<C>,
    pub template: &'static dyn Theme<C>,
}

impl<C> Clone for Active<C> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<C> Copy for Active<C> {}

impl<C: ThemeContext> Active<C> {
    /// is_child_theme().
    pub fn is_child_theme(&self) -> bool {
        self.stylesheet.stylesheet() != self.template.stylesheet()
    }

    fn theme(&self, stylesheet: &str) -> Option<&'static dyn Theme<C>> {
        [self.stylesheet, self.template]
            .into_iter()
            .find(|theme| theme.stylesheet() == stylesheet)
    }
}

/// Request state for the classic theme layer.
#[derive(Debug, Default)]
pub struct ClassicState {
    /// The PHP output buffer stack. Index 0 is the response body.
    pub output: Vec<Vec<u8>>,
    /// Template paths included so far (PHP's included-files list, which
    /// `require_once` consults).
    pub included: Vec<Vec<u8>>,
    /// $editor_styles from add_editor_style().
    pub editor_styles: Vec<String>,
    /// add_image_size() registrations: (name, width, height, crop).
    pub image_sizes: Vec<(String, i64, i64, bool)>,
    /// functions.php files ran and `after_setup_theme` fired.
    pub loaded: bool,
    /// The loaded classic theme's stylesheet and template, readable without
    /// the theme registry.
    pub theme: Option<(&'static str, &'static str)>,
    /// $_wp_theme_features, in registration order.
    pub supports: Vec<(String, Value)>,
    /// Constants defined by theme-support registration (BACKGROUND_COLOR, ...).
    pub constants: Vec<(String, Value)>,
    /// wp_nav_menu()'s static $menu_id_slugs.
    pub menu_id_slugs: nav_menu::MenuIdSlugs,
    /// $_wp_registered_nav_menus: (location, description).
    pub nav_menus: Vec<(String, String)>,
    /// The comments comments_template() loaded.
    pub comments: comment_template::CommentsState,
    /// Registered sidebars.
    pub widgets: widgets::WidgetState,
    /// The front-end style and script queues.
    pub assets: head::Assets,
    /// WP_Block_Styles_Registry: register_block_style() calls as
    /// (block name, style name, label), in registration order.
    pub block_styles: Vec<(String, String, String)>,
    /// register_block_pattern_category() calls as (name, label).
    pub pattern_categories: Vec<(String, String)>,
    /// register_block_pattern() calls in registration order.
    pub block_patterns: Vec<serde_json::Value>,
    /// A typed failure raised inside a hook callback; the hook dispatch was
    /// aborted and the caller turns it back into an error.
    pub error: Option<String>,
}

fn unsupported<T>(part: impl Into<String>) -> Result<T, ThemeError> {
    Err(ThemeError::Unsupported(part.into()))
}

fn option<C: ThemeContext>(ctx: &mut C, name: &str) -> Result<Vec<u8>, ThemeError> {
    match wprs_options::get(ctx, name, None)? {
        Value::String(s) => Ok(s),
        Value::Bool(false) => Ok(Vec::new()),
        _ => unsupported(format!("non-string {name} option")),
    }
}

/// get_stylesheet() / get_template(): the option through its filter.
fn theme_option<C: ThemeContext>(ctx: &mut C, name: &str) -> Result<String, ThemeError> {
    if ctx.hooks().has(name, None, None).to_bool() {
        return unsupported(format!("{name} filter callbacks"));
    }
    String::from_utf8(option(ctx, name)?)
        .map_err(|_| ThemeError::Unsupported(format!("non UTF-8 {name} option")))
}

/// The active theme when it is a compiled classic theme. `None` means the
/// active theme is not a classic theme (a bundled block theme serves it).
pub fn active<C: ThemeContext>(ctx: &mut C) -> Result<Option<Active<C>>, ThemeError> {
    let themes = ctx.classic_themes();
    if themes.is_empty() {
        return Ok(None);
    }
    let stylesheet = theme_option(ctx, "stylesheet")?;
    let Some(child) = themes.iter().find(|theme| theme.stylesheet() == stylesheet) else {
        return Ok(None);
    };
    let template = theme_option(ctx, "template")?;
    let Some(parent) = themes.iter().find(|theme| theme.stylesheet() == template) else {
        return unsupported(format!(
            "classic theme {stylesheet} with an uncompiled or block parent {template}"
        ));
    };
    Ok(Some(Active {
        stylesheet: *child,
        template: *parent,
    }))
}

/// Compiled themes installed in the site configuration or in use by the site.
pub fn installed<C: ThemeContext>(ctx: &mut C) -> Result<Vec<&'static dyn Theme<C>>, ThemeError> {
    let active = active(ctx)?;
    let configured = ctx.installed_classic_theme_names();
    Ok(ctx
        .classic_themes()
        .iter()
        .copied()
        .filter(|theme| {
            let name = theme.stylesheet();
            configured.iter().any(|configured| configured == name)
                || active.is_some_and(|active| active.stylesheet.stylesheet() == name)
        })
        .collect())
}

/// wp-settings.php: each active theme's functions.php, child first, then
/// `after_setup_theme`. Runs once per request.
pub fn load_theme<C: ThemeContext>(ctx: &mut C) -> Result<Option<Active<C>>, ThemeError> {
    let Some(active) = active(ctx)? else {
        return Ok(None);
    };
    if ctx.theme_state().classic.loaded {
        return Ok(Some(active));
    }
    ctx.theme_state().classic.loaded = true;
    ctx.theme_state().classic.theme =
        Some((active.stylesheet.stylesheet(), active.template.stylesheet()));
    // default-filters.php ran before the theme's functions.php.
    head::register_defaults(ctx);
    let mut themes = vec![active.stylesheet];
    if active.is_child_theme() {
        themes.push(active.template);
    }
    for theme in themes {
        // wp_enable_block_templates on after_setup_theme would add
        // block-templates support for a theme with theme.json.
        if theme.theme_json().is_some() {
            return unsupported(format!(
                "classic theme {} with theme.json",
                theme.stylesheet()
            ));
        }
        theme.setup(ctx)?;
    }
    do_action(ctx, "after_setup_theme", &[]);
    take_hook_error(ctx)?;
    Ok(Some(active))
}

/// The `init` action for a classic theme, after the core init steps the
/// caller ran: wp_widgets_init() at priority 1, then the theme's callbacks.
pub fn init<C: ThemeContext + 'static>(ctx: &mut C) -> Result<(), ThemeError> {
    if loaded(ctx).is_none() {
        return Ok(());
    }
    widgets::wp_widgets_init(ctx)?;
    do_action(ctx, "init", &[]);
    take_hook_error(ctx)?;
    // check_theme_switched() on init at priority 99, after the theme's own
    // init callbacks (none of the compiled themes' run later).
    if !option(ctx, "theme_switched")?.is_empty() {
        ctx.check_theme_switched()?;
    }
    // wp-settings.php: wp_loaded once WordPress, the theme and init ran.
    do_action(ctx, "wp_loaded", &[]);
    take_hook_error(ctx)
}

/// WP_Privacy_Policy_Content::$policy_content beyond core's own section:
/// (plugin_name, policy_text) added by wp_add_privacy_policy_content().
#[derive(Debug, Default)]
pub struct PrivacyPolicyContent(pub Vec<(Vec<u8>, Vec<u8>)>);

/// wp_add_privacy_policy_content( $plugin_name, $policy_text ) during
/// admin_init: WP_Privacy_Policy_Content::add().
pub fn wp_add_privacy_policy_content<C: ThemeContext>(
    ctx: &mut C,
    plugin_name: &[u8],
    policy_text: &[u8],
) -> Result<(), ThemeError> {
    if !ctx.hooks().doing(Some("admin_init")) && ctx.hooks().did_action("admin_init") == 0 {
        return unsupported("wp_add_privacy_policy_content() outside admin_init");
    }
    if plugin_name.is_empty()
        || plugin_name == b"0"
        || policy_text.is_empty()
        || policy_text == b"0"
    {
        return Ok(());
    }
    let entry = (plugin_name.to_vec(), policy_text.to_vec());
    let content = &mut ctx
        .theme_state()
        .features
        .get_mut::<PrivacyPolicyContent>()
        .0;
    if !content.contains(&entry) {
        content.push(entry);
    }
    Ok(())
}

/// The (stylesheet, template) of the classic theme this request loaded, or
/// None when a block theme serves it.
pub fn loaded<C: ThemeContext>(ctx: &mut C) -> Option<(&'static str, &'static str)> {
    ctx.theme_state().classic.theme
}

/// add_action( $hook, $callback, $priority ) for a Rust callback that
/// takes no arguments. `id` names the PHP callable so has_action() and
/// remove_action() find it. A failure aborts the dispatch and is returned
/// by the code that fired the hook.
pub fn add_action<C: ThemeContext + 'static>(
    ctx: &mut C,
    hook: &str,
    id: &str,
    priority: i64,
    f: fn(&mut C) -> Result<(), ThemeError>,
) {
    let function = std::sync::Arc::new(move |ctx: &mut C, _: &[Value]| {
        if let Err(error) = f(ctx) {
            hook_error(ctx, error);
        }
        Value::Null
    });
    ctx.hooks().add(
        hook,
        id,
        priority,
        wprs_hooks::Callback {
            function,
            accepted_args: 0,
        },
    );
}

/// add_filter( $hook, $callback, $priority, $accepted_args ) for a Rust
/// callback. On failure the dispatch aborts and the first argument is
/// returned unchanged.
pub fn add_filter<C: ThemeContext + 'static>(
    ctx: &mut C,
    hook: &str,
    id: &str,
    priority: i64,
    accepted_args: i64,
    f: fn(&mut C, &[Value]) -> Result<Value, ThemeError>,
) {
    let function = std::sync::Arc::new(move |ctx: &mut C, args: &[Value]| match f(ctx, args) {
        Ok(value) => value,
        Err(error) => {
            hook_error(ctx, error);
            args.first().cloned().unwrap_or(Value::Null)
        }
    });
    ctx.hooks().add(
        hook,
        id,
        priority,
        wprs_hooks::Callback {
            function,
            accepted_args,
        },
    );
}

/// register_block_style( $block_name, array( 'name' => ..., 'label' => ... ) )
/// for a style without inline CSS or a style handle. A second registration
/// of the same name replaces the first in place.
pub fn register_block_style<C: ThemeContext>(ctx: &mut C, block: &str, name: &str, label: &str) {
    let styles = &mut ctx.theme_state().classic.block_styles;
    match styles.iter_mut().find(|(b, n, _)| b == block && n == name) {
        Some(style) => style.2 = label.to_owned(),
        None => styles.push((block.to_owned(), name.to_owned(), label.to_owned())),
    }
}

/// register_block_pattern_category( $name, array( 'label' => $label ) ).
/// A registered name is not registered again.
pub fn register_block_pattern_category<C: ThemeContext>(ctx: &mut C, name: &str, label: &str) {
    let categories = &mut ctx.theme_state().classic.pattern_categories;
    if categories.iter().all(|(n, _)| n != name) {
        categories.push((name.to_owned(), label.to_owned()));
    }
}

/// register_block_pattern( $pattern_name, $pattern_properties ).
/// Replaces an existing pattern with the same `name` in place.
pub fn register_block_pattern<C: ThemeContext>(ctx: &mut C, pattern: serde_json::Value) {
    let Some(name) = pattern["name"].as_str() else {
        return;
    };
    let patterns = &mut ctx.theme_state().classic.block_patterns;
    match patterns
        .iter_mut()
        .find(|p| p["name"].as_str() == Some(name))
    {
        Some(slot) => *slot = pattern,
        None => patterns.push(pattern),
    }
}

/// WP_Block_Patterns_Registry::get_all_registered() entries registered by the
/// loaded classic theme, in registration order.
pub fn registered_block_patterns<C: ThemeContext>(ctx: &mut C) -> Vec<serde_json::Value> {
    ctx.theme_state().classic.block_patterns.clone()
}

/// WP_Block_Styles_Registry::get_all_registered(): the styles grouped by
/// block, blocks in the order their first style was registered.
pub fn registered_block_styles<C: ThemeContext>(ctx: &mut C) -> Vec<(String, String, String)> {
    let styles = ctx.theme_state().classic.block_styles.clone();
    let mut blocks: Vec<&str> = Vec::new();
    for (block, ..) in &styles {
        if !blocks.contains(&block.as_str()) {
            blocks.push(block);
        }
    }
    let mut out = Vec::new();
    for block in blocks {
        out.extend(styles.iter().filter(|(b, ..)| b == block).cloned());
    }
    out
}

/// get_block_editor_theme_styles() for the loaded classic theme: each
/// add_editor_style() sheet found in the stylesheet or template directory,
/// as ( css, baseURL ). Remote sheets are not ported.
pub fn block_editor_theme_styles<C: ThemeContext + 'static>(
    ctx: &mut C,
) -> Result<Vec<(&'static str, String)>, ThemeError> {
    let editor_styles = ctx.theme_state().classic.editor_styles.clone();
    if editor_styles.is_empty() || !supports::current_theme_supports(ctx, "editor-styles", &[])? {
        return Ok(Vec::new());
    }
    for hook in ["theme_file_path", "theme_file_uri"] {
        if ctx.hooks().has(hook, None, None).to_bool() {
            return unsupported(format!("{hook} filters"));
        }
    }
    let Some(active) = active(ctx)? else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for style in editor_styles {
        if style.starts_with("http:") || style.starts_with("https:") || style.starts_with("//") {
            return unsupported("remote editor styles");
        }
        // get_theme_file_path(): the child theme's file first.
        let file = style.trim_start_matches('/');
        let relative = file.strip_prefix("./").unwrap_or(file);
        let Some((theme, css)) = [active.stylesheet, active.template]
            .into_iter()
            .find_map(|theme| theme.file_contents(relative).map(|css| (theme, css)))
        else {
            if [active.stylesheet, active.template]
                .iter()
                .any(|theme| theme.files().contains(&relative))
            {
                return unsupported("editor styles without embedded contents");
            }
            continue;
        };
        // get_theme_file_uri(): the stylesheet directory URI unless only
        // the parent has the file.
        if theme.stylesheet() != active.stylesheet.stylesheet() {
            return unsupported("editor styles from a parent theme");
        }
        let uri = crate::patterns::template_directory_uri(ctx)?;
        out.push((css, format!("{uri}/{file}")));
    }
    Ok(out)
}

/// add_editor_style( $stylesheet ): a string or a list of strings.
pub fn add_editor_style<C: ThemeContext>(
    ctx: &mut C,
    stylesheet: &[String],
) -> Result<(), ThemeError> {
    supports::add_theme_support(ctx, "editor-style", Vec::new())?;
    let mut sheets = stylesheet.to_vec();
    if general::is_rtl(ctx)? {
        let rtl = sheets
            .first()
            .map(|first| first.replace(".css", "-rtl.css"));
        sheets.extend(rtl);
    }
    ctx.theme_state().classic.editor_styles.extend(sheets);
    Ok(())
}

/// remove_editor_styles(): `$is_admin` is is_admin().
pub fn remove_editor_styles<C: ThemeContext>(
    ctx: &mut C,
    is_admin: bool,
) -> Result<bool, ThemeError> {
    if !supports::current_theme_supports(ctx, "editor-style", &[])? {
        return Ok(false);
    }
    // _remove_theme_support( 'editor-style' )
    ctx.theme_state()
        .classic
        .supports
        .retain(|(known, _)| known != "editor-style");
    if is_admin {
        ctx.theme_state().classic.editor_styles.clear();
    }
    Ok(true)
}

#[derive(Debug, Default)]
struct RemovedCoreImageSizes {
    removed: Vec<String>,
}

fn is_core_additional_image_size(name: &str) -> bool {
    matches!(name, "1536x1536" | "2048x2048")
}

/// Whether a core additional image size (`1536x1536`, `2048x2048`) was removed
/// with `remove_image_size()`.
pub fn is_core_image_size_removed<C: ThemeContext>(ctx: &mut C, name: &str) -> bool {
    ctx.theme_state()
        .features
        .get_mut::<RemovedCoreImageSizes>()
        .removed
        .iter()
        .any(|s| s == name)
}

/// add_image_size( $name, $width, $height, $crop ).
pub fn add_image_size<C: ThemeContext>(
    ctx: &mut C,
    name: &str,
    width: i64,
    height: i64,
    crop: bool,
) {
    let size = (name.to_owned(), width.abs(), height.abs(), crop);
    let sizes = &mut ctx.theme_state().classic.image_sizes;
    match sizes.iter_mut().find(|(known, ..)| known == name) {
        Some(entry) => *entry = size,
        None => sizes.push(size),
    }
    ctx.theme_state()
        .features
        .get_mut::<RemovedCoreImageSizes>()
        .removed
        .retain(|s| s != name);
}

/// has_image_size( $name ).
pub fn has_image_size<C: ThemeContext>(ctx: &mut C, name: &str) -> bool {
    if ctx
        .theme_state()
        .classic
        .image_sizes
        .iter()
        .any(|(known, ..)| known == name)
    {
        return true;
    }
    is_core_additional_image_size(name) && !is_core_image_size_removed(ctx, name)
}

/// remove_image_size( $name ).
pub fn remove_image_size<C: ThemeContext>(ctx: &mut C, name: &str) -> bool {
    let sizes = &mut ctx.theme_state().classic.image_sizes;
    if let Some(pos) = sizes.iter().position(|(known, ..)| known == name) {
        sizes.remove(pos);
        if is_core_additional_image_size(name) {
            let removed = &mut ctx
                .theme_state()
                .features
                .get_mut::<RemovedCoreImageSizes>()
                .removed;
            if !removed.iter().any(|s| s == name) {
                removed.push(name.to_owned());
            }
        }
        return true;
    }
    if is_core_additional_image_size(name) {
        let removed = &mut ctx
            .theme_state()
            .features
            .get_mut::<RemovedCoreImageSizes>()
            .removed;
        if !removed.iter().any(|s| s == name) {
            removed.push(name.to_owned());
            return true;
        }
    }
    false
}

/// set_post_thumbnail_size( $width, $height, $crop ).
pub fn set_post_thumbnail_size<C: ThemeContext>(ctx: &mut C, width: i64, height: i64, crop: bool) {
    add_image_size(ctx, "post-thumbnail", width, height, crop);
}

/// Records a failure raised inside a hook callback and stops the dispatch.
pub fn hook_error<C: ThemeContext>(ctx: &mut C, error: ThemeError) {
    let state = &mut ctx.theme_state().classic;
    if state.error.is_none() {
        state.error = Some(error.to_string());
    }
    ctx.hooks().abort();
}

/// Turns a failure recorded by [`hook_error`] back into an error.
pub fn take_hook_error<C: ThemeContext>(ctx: &mut C) -> Result<(), ThemeError> {
    match ctx.theme_state().classic.error.take() {
        Some(error) => {
            ctx.hooks().resume();
            Err(ThemeError::Unsupported(error))
        }
        None => Ok(()),
    }
}

/// `echo`: appends to the innermost output buffer.
pub fn echo<C: ThemeContext>(ctx: &mut C, bytes: impl AsRef<[u8]>) {
    let output = &mut ctx.theme_state().classic.output;
    if output.is_empty() {
        output.push(Vec::new());
    }
    output
        .last_mut()
        .expect("output buffer")
        .extend_from_slice(bytes.as_ref());
}

/// ob_start().
pub fn ob_start<C: ThemeContext>(ctx: &mut C) {
    let output = &mut ctx.theme_state().classic.output;
    if output.is_empty() {
        output.push(Vec::new());
    }
    output.push(Vec::new());
}

/// ob_get_clean(): the innermost buffer's contents, or `None` when no buffer
/// was started.
pub fn ob_get_clean<C: ThemeContext>(ctx: &mut C) -> Option<Vec<u8>> {
    let output = &mut ctx.theme_state().classic.output;
    if output.len() < 2 {
        return None;
    }
    output.pop()
}

/// ABSPATH . 'wp-content/themes' (get_theme_root()).
pub fn theme_root<C: ThemeContext>(ctx: &mut C) -> Vec<u8> {
    [ctx.abspath().as_slice(), b"wp-content/themes"].concat()
}

/// get_stylesheet_directory() / get_template_directory() for a theme.
pub fn theme_directory<C: ThemeContext>(ctx: &mut C, theme: &str) -> Vec<u8> {
    [theme_root(ctx).as_slice(), b"/", theme.as_bytes()].concat()
}

/// ABSPATH . WPINC . '/theme-compat'.
pub fn compat_directory<C: ThemeContext>(ctx: &mut C) -> Vec<u8> {
    [ctx.abspath().as_slice(), b"wp-includes/theme-compat"].concat()
}

/// A template located by locate_template().
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Located {
    /// A file in a theme directory, by theme directory name and relative path.
    Theme { theme: &'static str, name: Vec<u8> },
    /// A file in wp-includes/theme-compat.
    Compat(Vec<u8>),
}

impl Located {
    /// The file path that hooks see.
    pub fn path<C: ThemeContext>(&self, ctx: &mut C) -> Vec<u8> {
        match self {
            Self::Theme { theme, name } => {
                [theme_directory(ctx, theme).as_slice(), b"/", name].concat()
            }
            Self::Compat(name) => [compat_directory(ctx).as_slice(), b"/", name].concat(),
        }
    }
}

/// The theme-compat files shipped in wp-includes/theme-compat.
pub const COMPAT_FILES: &[&str] = &[
    "comments.php",
    "embed-404.php",
    "embed-content.php",
    "embed.php",
    "footer-embed.php",
    "footer.php",
    "header-embed.php",
    "header.php",
    "sidebar.php",
];

/// locate_template( $template_names ): the first name found in the child
/// theme, then (for a child theme) the parent theme, then theme-compat.
pub fn locate_template<C: ThemeContext>(
    ctx: &mut C,
    active: Active<C>,
    names: &[Vec<u8>],
) -> Result<Option<Located>, ThemeError> {
    let _ = ctx;
    let undeclared = active.stylesheet.files().is_empty() || active.template.files().is_empty();
    if undeclared
        && let Some(name) = names
            .iter()
            .find(|name| !name.is_empty() && name.as_slice() != b"0" && !name.ends_with(b".php"))
    {
        // style.css, assets and subdirectories exist for file_exists(); a
        // theme without its file list cannot answer that.
        return unsupported(format!(
            "template lookup of non-PHP file {}",
            String::from_utf8_lossy(name)
        ));
    }
    let child = registry(active.stylesheet);
    let child_files = active.stylesheet.files();
    let parent = active.is_child_theme().then(|| registry(active.template));
    let parent_files = active.template.files();
    let shipped = |files: &[&str], name: &[u8]| files.iter().any(|f| f.as_bytes() == name);
    hierarchy::locate(
        names,
        |name| child.get(name).is_some() || shipped(child_files, name),
        parent.as_ref().map(|parent| {
            move |name: &[u8]| parent.get(name).is_some() || shipped(parent_files, name)
        }),
        |name| COMPAT_FILES.iter().any(|file| file.as_bytes() == name),
    )
    .map(|found| {
        found.map(|(origin, name)| match origin {
            hierarchy::Origin::Stylesheet => Located::Theme {
                theme: active.stylesheet.stylesheet(),
                name,
            },
            hierarchy::Origin::Template => Located::Theme {
                theme: active.template.stylesheet(),
                name,
            },
            hierarchy::Origin::Compat => Located::Compat(name),
        })
    })
}

fn registry<C: ThemeContext>(theme: &dyn Theme<C>) -> Templates<C> {
    let mut templates = Templates::default();
    theme.templates(&mut templates);
    templates
}

/// The template a path names, after realpath() and is_file(): a registered
/// template of the active theme or its parent, or a theme-compat file.
pub fn resolve_path<C: ThemeContext>(
    ctx: &mut C,
    active: Active<C>,
    path: &[u8],
) -> Result<Option<Located>, ThemeError> {
    let Some(path) = hierarchy::realpath(path)? else {
        return Ok(None);
    };
    let compat = [compat_directory(ctx).as_slice(), b"/"].concat();
    if let Some(name) = path.strip_prefix(compat.as_slice()) {
        return Ok(COMPAT_FILES
            .iter()
            .any(|file| file.as_bytes() == name)
            .then(|| Located::Compat(name.to_vec())));
    }
    for theme in [active.stylesheet, active.template] {
        let directory = [theme_directory(ctx, theme.stylesheet()).as_slice(), b"/"].concat();
        if let Some(name) = path.strip_prefix(directory.as_slice()) {
            return Ok(registry(theme).get(name).map(|_| Located::Theme {
                theme: theme.stylesheet(),
                name: name.to_vec(),
            }));
        }
    }
    unsupported(format!(
        "template path outside the active theme: {}",
        String::from_utf8_lossy(&path)
    ))
}

/// Runs a located template file (`include`/`require`). With `once`, a file
/// already included in this request is skipped (`require_once`).
pub fn include<C: ThemeContext>(
    ctx: &mut C,
    active: Active<C>,
    located: &Located,
    once: bool,
    args: &PhpArray,
) -> Result<(), ThemeError> {
    let path = located.path(ctx);
    if once && ctx.theme_state().classic.included.contains(&path) {
        return Ok(());
    }
    let template = match located {
        Located::Compat(name) => {
            return unsupported(format!(
                "theme-compat/{} templates",
                String::from_utf8_lossy(name)
            ));
        }
        Located::Theme { theme, name } => {
            let Some(theme) = active.theme(theme) else {
                return unsupported(format!("template of inactive theme {theme}"));
            };
            match registry(theme).get(name) {
                Some(template) => template,
                None => {
                    return unsupported(format!(
                        "unregistered template {}",
                        String::from_utf8_lossy(name)
                    ));
                }
            }
        }
    };
    ctx.theme_state().classic.included.push(path);
    template(ctx, args)
}

/// load_template( $_template_file, $load_once, $args ).
pub fn load_template<C: ThemeContext>(
    ctx: &mut C,
    active: Active<C>,
    located: &Located,
    load_once: bool,
    args: &PhpArray,
) -> Result<(), ThemeError> {
    let path = Value::String(located.path(ctx));
    let hook_args = [path, Value::Bool(load_once), Value::Array(args.clone())];
    do_action(ctx, "wp_before_load_template", &hook_args);
    take_hook_error(ctx)?;
    include(ctx, active, located, load_once, args)?;
    do_action(ctx, "wp_after_load_template", &hook_args);
    take_hook_error(ctx)
}

/// locate_template( $template_names, $load, $load_once, $args ): the
/// located template, loaded when `load` is set.
pub fn locate_and_load<C: ThemeContext>(
    ctx: &mut C,
    active: Active<C>,
    names: &[Vec<u8>],
    load: bool,
    load_once: bool,
    args: &PhpArray,
) -> Result<Option<Located>, ThemeError> {
    let located = locate_template(ctx, active, names)?;
    if load && let Some(located) = &located {
        load_template(ctx, active, located, load_once, args)?;
    }
    Ok(located)
}

/// template-loader.php for a classic theme, after template_redirect: the
/// located template is included and the output buffer becomes the body.
pub fn serve<C: ThemeContext>(
    ctx: &mut C,
    main: &wprs_query::wp_query::WpQuery,
    active: Active<C>,
) -> Result<crate::Response, ThemeError> {
    ctx.theme_state().main = Some(main.clone());
    ctx.feed_state().post = main.posts.first().cloned();
    ctx.feed_state().wp_query = Some(std::sync::Arc::new(main.clone()));
    ctx.theme_state().admin_bar = crate::admin_bar::showing(ctx)?;
    // template_redirect priority 0: _wp_admin_bar_init().
    head::admin_bar_init(ctx)?;
    let template = hierarchy::template_loader(ctx, active, main)?;
    ctx.theme_state().classic.output = vec![Vec::new()];
    if let Some(path) = template
        && let Some(located) = resolve_path(ctx, active, &path)?
    {
        let path = Value::String(located.path(ctx));
        do_action(ctx, "wp_before_include_template", &[path]);
        take_hook_error(ctx)?;
        include(ctx, active, &located, false, &PhpArray::new())?;
    }
    // Open buffers are flushed at shutdown.
    let body = head::flush_output(ctx)?;
    let headers = crate::document_headers(ctx, main)?;
    let status = if ctx.theme_state().sent_404 { 404 } else { 200 };
    Ok(crate::Response {
        status,
        headers,
        body,
    })
}
