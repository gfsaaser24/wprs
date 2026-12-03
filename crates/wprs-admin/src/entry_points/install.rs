//! wp-admin/install.php and the not-installed redirect (wp-settings.php's
//! wp_not_installed()).
//!
//! `wprs serve` on a database without any table starts in setup mode
//! (`Setup`): every request except public assets and install.php redirects to
//! install.php, which renders the setup form, its validation errors and, after
//! wp_install(), the success screen. The process then serves the installed
//! site without a restart. On an installed site install.php answers "Already
//! Installed".
//!
//! As SPEC §6.21 requires, the translations API is never called, so the
//! language chooser (step 0) is skipped as it is when WordPress cannot reach
//! wordpress.org; installed language packs (non-English setup) are refused.
//! The PHP and MySQL requirement checks do not apply: the MySQL version is
//! checked when the database is opened.
use crate::{Boot, Ctx};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use wprs_feeds::Response;
use wprs_hooks::HookContext;
use wprs_php::{Key, PhpArray, Value};
use wprs_scripts::Dependencies;

type Result<T> = std::result::Result<T, String>;

fn unsupported<T>(part: &str) -> Result<T> {
    Err(format!("install.php behavior is not implemented: {part}"))
}

/// Setup mode state: the configuration install.php needs and whether this
/// process has completed the installation.
pub(crate) struct Setup {
    pub database: wprs_db::DatabaseConfig,
    pub force_ssl_admin: bool,
    /// DO_NOT_UPGRADE_GLOBAL_TABLES is defined.
    pub do_not_upgrade_global_tables: bool,
    /// WP_SITEURL or WP_HOME is defined (not ported).
    pub site_url_constant: bool,
    pub installed: AtomicBool,
    /// The scheduler starts once the site is installed (unless DISABLE_WP_CRON).
    pub cron: bool,
    pub runtime: tokio::runtime::Handle,
}

impl Setup {
    pub(crate) fn pending(&self) -> bool {
        !self.installed.load(Ordering::SeqCst)
    }
}

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn esc_attr(ctx: &mut Ctx, value: &[u8]) -> Result<Vec<u8>> {
    wprs_feeds::content::esc_attr(ctx, value).map_err(|e| e.to_string())
}

fn esc_url(ctx: &mut Ctx, value: &[u8]) -> Result<Vec<u8>> {
    wprs_feeds::content::esc_url(ctx, value).map_err(|e| e.to_string())
}

/// PHP trim()'s default character list.
fn trim(value: &[u8]) -> &[u8] {
    wprs_auth::pluggable::php_trim(value)
}

/// nocache_headers().
fn nocache_headers() -> Vec<(String, String)> {
    vec![
        ("Expires".into(), "Wed, 11 Jan 1984 05:00:00 GMT".into()),
        (
            "Cache-Control".into(),
            "no-cache, must-revalidate, max-age=0, no-store, private".into(),
        ),
    ]
}

/// functions.php::wp_guess_url() without WP_SITEURL, for a site installed at
/// the document root: requests for wp-admin/ or wp-login.php strip that part
/// of the request URI; other entry points are in ABSPATH. is_ssl() is false
/// (wprs serves plain HTTP).
fn wp_guess_url(ctx: &Ctx) -> Result<String> {
    let uri = &ctx.request_uri;
    let contains = |needle: &[u8]| uri.windows(needle.len()).any(|w| w == needle);
    let path: &[u8] = if contains(b"wp-admin") || contains(b"wp-login.php") {
        // preg_replace( '#/(wp-admin/?.*|wp-login\.php.*)#i', '', $uri ).
        let lower = uri.to_ascii_lowercase();
        let at = (0..lower.len()).find(|&i| {
            lower[i..].starts_with(b"/wp-admin") || lower[i..].starts_with(b"/wp-login.php")
        });
        match at {
            Some(at) => &uri[..at],
            None => uri,
        }
    } else {
        b""
    };
    if ctx.request_host.is_empty() {
        return unsupported("wp_guess_url without a Host header");
    }
    let scheme = if ctx.is_ssl() {
        b"https://".as_slice()
    } else {
        b"http://".as_slice()
    };
    let url = [scheme, &ctx.request_host, path].concat();
    let mut url = String::from_utf8(url).map_err(|_| {
        "install.php behavior is not implemented: non-UTF-8 site address".to_string()
    })?;
    while url.ends_with('/') {
        url.pop();
    }
    if url.contains(['\'', '"', '<', '>', '\\', ' ']) {
        return unsupported("site addresses with quotes, brackets or spaces");
    }
    Ok(url)
}

/// wp_not_installed(): nocache_headers() and a redirect to install.php.
pub(crate) fn wp_not_installed(ctx: &mut Ctx) -> Result<Option<Response>> {
    let link = format!("{}/wp-admin/install.php", wp_guess_url(ctx)?);
    crate::login::redirect(ctx, nocache_headers(), link.into_bytes(), 302).map(Some)
}

/// The installer's request values: `$_GET`, `$_POST` (form bodies only) and
/// `$_REQUEST` (GET then POST, magic-quoted as wp_magic_quotes() leaves it).
struct Request {
    get: PhpArray,
    post: Option<PhpArray>,
}

impl Request {
    fn read(ctx: &Ctx, query: &str) -> Result<Self> {
        let Some(get) = wprs_php::functions::parse_str(query.as_bytes()) else {
            return unsupported("array query arguments");
        };
        let form = ctx.rest_body.1.as_ref().is_some_and(|v| {
            v.split(|b| *b == b';').next().is_some_and(|v| {
                v.trim_ascii()
                    .eq_ignore_ascii_case(b"application/x-www-form-urlencoded")
            })
        });
        let post = if ctx.method == "POST" && form {
            let Some(post) = wprs_php::functions::parse_str(&ctx.rest_body.0) else {
                return unsupported("array-valued installer form fields");
            };
            Some(post)
        } else if ctx.method == "POST" && !ctx.rest_body.0.is_empty() {
            return unsupported("non-form installer POST bodies");
        } else {
            None
        };
        Ok(Self { get, post })
    }

    /// `$_POST[$name]` as PHP received it (wp_unslash( $_POST[...] )).
    fn post(&self, name: &str) -> Option<Vec<u8>> {
        match self.post.as_ref()?.get(&key(name))? {
            Value::String(value) => Some(value.clone()),
            _ => None,
        }
    }

    /// `$_REQUEST[$name]`, still magic-quoted.
    fn request_slashed(&self, name: &str) -> Option<Vec<u8>> {
        let value = self
            .post
            .as_ref()
            .and_then(|post| post.get(&key(name)))
            .or_else(|| self.get.get(&key(name)))?;
        match value {
            Value::String(value) => Some(addslashes(value)),
            _ => None,
        }
    }
}

/// addslashes(), as wp_magic_quotes() applies to request values.
fn addslashes(value: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(value.len());
    for &byte in value {
        match byte {
            b'\'' | b'"' | b'\\' => {
                out.push(b'\\');
                out.push(byte);
            }
            0 => out.extend_from_slice(b"\\0"),
            _ => out.push(byte),
        }
    }
    out
}

/// PHP empty() for a string value.
fn empty(value: &[u8]) -> bool {
    value.is_empty() || value == b"0"
}

/// The installer page under construction.
struct Page {
    out: Vec<u8>,
    /// determine_locale()'s installer branch: sanitize_locale_name( $_REQUEST['language'] ).
    locale: Vec<u8>,
    scripts: Dependencies,
    styles: Dependencies,
}

impl Page {
    fn w(&mut self, text: &str) {
        self.out.extend_from_slice(text.as_bytes());
    }
    fn wb(&mut self, bytes: &[u8]) {
        self.out.extend_from_slice(bytes);
    }

    /// display_header( $body_classes ).
    fn display_header(&mut self, ctx: &mut Ctx, body_classes: &str) -> Result<()> {
        // language_attributes(): determine_locale() while installing is the
        // requested language, sanitized; otherwise en_US.
        let lang = if self.locale.is_empty() {
            b"en-US".to_vec()
        } else {
            self.locale
                .iter()
                .map(|&b| if b == b'_' { b'-' } else { b })
                .collect()
        };
        let lang = esc_attr(ctx, &lang)?;
        self.w("<!DOCTYPE html>\n<html lang=\"");
        self.wb(&lang);
        self.w("\">\n<head>\n\t<meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0\" />\n\t<meta http-equiv=\"Content-Type\" content=\"text/html; charset=utf-8\" />\n\t<meta name=\"robots\" content=\"noindex,nofollow\" />\n\t<title>WordPress &rsaquo; Installation</title>\n\t");
        // wp_admin_css( 'install', true ): wp_print_styles( 'install' ).
        let mut out = Vec::new();
        wprs_scripts::print_handles(ctx, &mut self.styles, &["install"], &mut out)
            .map_err(|e| e.to_string())?;
        self.wb(&out);
        self.w("</head>\n<body class=\"wp-core-ui admin-color-modern");
        if !body_classes.is_empty() {
            self.w(" ");
            self.w(body_classes);
        }
        self.w("\">\n<p id=\"logo\">WordPress</p>\n\n\t");
        Ok(())
    }

    /// display_setup_form( $error ).
    fn display_setup_form(
        &mut self,
        ctx: &mut Ctx,
        request: &Request,
        error: Option<&str>,
    ) -> Result<()> {
        let user_table = {
            use wprs_query::QueryContext;
            // $wpdb->prepare( 'SHOW TABLES LIKE %s', $wpdb->esc_like( $wpdb->users ) ).
            let table = format!("{}users", ctx.table_prefix()).replace('_', "\\\\_");
            !ctx.query_rows(&format!("SHOW TABLES LIKE '{table}'"))
                .map_err(|e| e.to_string())?
                .is_empty()
        };
        let mut blog_public = 1;
        if request.post("weblog_title").is_some()
            && let Some(public) = request.post("blog_public")
        {
            blog_public = Value::String(public).to_int();
        }
        let weblog_title = trim(&request.post("weblog_title").unwrap_or_default()).to_vec();
        let user_name = trim(&request.post("user_name").unwrap_or_default()).to_vec();
        let admin_email = trim(&request.post("admin_email").unwrap_or_default()).to_vec();
        if let Some(error) = error {
            self.w("<h1>Welcome</h1>\n<p class=\"message\">");
            self.w(error);
            self.w("</p>\n");
        }
        self.w("<form id=\"setup\" method=\"post\" action=\"install.php?step=2\" novalidate=\"novalidate\">\n\t<table class=\"form-table\" role=\"presentation\">\n\t\t<tr>\n\t\t\t<th scope=\"row\"><label for=\"weblog_title\">Site Title</label></th>\n\t\t\t<td><input name=\"weblog_title\" type=\"text\" id=\"weblog_title\" size=\"25\" value=\"");
        let value = esc_attr(ctx, &weblog_title)?;
        self.wb(&value);
        self.w("\" /></td>\n\t\t</tr>\n\t\t<tr>\n\t\t\t<th scope=\"row\"><label for=\"user_login\">Username</label></th>\n\t\t\t<td>\n\t\t\t");
        if user_table {
            self.w("User(s) already exists.<input name=\"user_name\" type=\"hidden\" value=\"admin\" />");
        } else {
            self.w("\t\t\t\t<input name=\"user_name\" type=\"text\" id=\"user_login\" size=\"25\" aria-describedby=\"user-name-desc\" value=\"");
            let sanitized = sanitize_user(ctx, &user_name)?;
            let value = esc_attr(ctx, &sanitized)?;
            self.wb(&value);
            self.w("\" />\n\t\t\t\t<p id=\"user-name-desc\">Usernames can have only alphanumeric characters, spaces, underscores, hyphens, periods, and the @ symbol.</p>\n\t\t\t\t");
        }
        self.w("\t\t\t</td>\n\t\t</tr>\n\t\t");
        if !user_table {
            let posted = request.post("admin_password");
            let initial_password = match &posted {
                Some(password) => password.clone(),
                None => wprs_auth::pluggable::generate_password_special(18)
                    .map_err(|_| {
                        "install.php behavior is not implemented: random password generation failed"
                            .to_string()
                    })?
                    .into_bytes(),
            };
            self.w("\t\t<tr class=\"form-field form-required user-pass1-wrap\">\n\t\t\t<th scope=\"row\">\n\t\t\t\t<label for=\"pass1\">\n\t\t\t\t\tPassword\t\t\t\t</label>\n\t\t\t</th>\n\t\t\t<td>\n\t\t\t\t<div class=\"wp-pwd\">\n\t\t\t\t\t\t\t\t\t\t<div class=\"password-input-wrapper\">\n\t\t\t\t\t\t<input type=\"password\" name=\"admin_password\" id=\"pass1\" class=\"regular-text\" autocomplete=\"new-password\" spellcheck=\"false\" data-reveal=\"1\" data-pw=\"");
            let value = esc_attr(ctx, &initial_password)?;
            self.wb(&value);
            self.w("\" aria-describedby=\"pass-strength-result admin-password-desc\" />\n\t\t\t\t\t\t<div id=\"pass-strength-result\" aria-live=\"polite\"></div>\n\t\t\t\t\t</div>\n\t\t\t\t\t<button type=\"button\" class=\"button wp-hide-pw user-new-password-toggle hide-if-no-js\" data-start-masked=\"");
            self.w(if posted.is_some() { "1" } else { "0" });
            self.w("\" data-toggle=\"0\" aria-label=\"Hide password\">\n\t\t\t\t\t\t<span class=\"dashicons dashicons-hidden\"></span>\n\t\t\t\t\t\t<span class=\"text\">Hide</span>\n\t\t\t\t\t</button>\n\t\t\t\t</div>\n\t\t\t\t<p id=\"admin-password-desc\"><span class=\"description important hide-if-no-js\">\n\t\t\t\t<strong>Important:</strong>\n\t\t\t\t\t\t\t\tYou will need this password to log&nbsp;in. Please store it in a secure location.</span></p>\n\t\t\t</td>\n\t\t</tr>\n\t\t<tr class=\"form-field form-required user-pass2-wrap hide-if-js\">\n\t\t\t<th scope=\"row\">\n\t\t\t\t<label for=\"pass2\">Repeat Password\t\t\t\t\t<span class=\"description\">(required)</span>\n\t\t\t\t</label>\n\t\t\t</th>\n\t\t\t<td>\n\t\t\t\t<input type=\"password\" name=\"admin_password2\" id=\"pass2\" autocomplete=\"new-password\" spellcheck=\"false\" />\n\t\t\t</td>\n\t\t</tr>\n\t\t<tr class=\"pw-weak\">\n\t\t\t<th scope=\"row\">Confirm Password</th>\n\t\t\t<td>\n\t\t\t\t<label>\n\t\t\t\t\t<input type=\"checkbox\" name=\"pw_weak\" class=\"pw-checkbox\" />\n\t\t\t\t\tConfirm use of weak password\t\t\t\t</label>\n\t\t\t</td>\n\t\t</tr>\n\t\t");
        }
        self.w("\t\t<tr>\n\t\t\t<th scope=\"row\"><label for=\"admin_email\">Your Email</label></th>\n\t\t\t<td><input name=\"admin_email\" type=\"email\" id=\"admin_email\" size=\"25\" aria-describedby=\"admin-email-desc\" value=\"");
        let value = esc_attr(ctx, &admin_email)?;
        self.wb(&value);
        self.w("\" />\n\t\t\t<p id=\"admin-email-desc\">Double-check your email address before continuing.</p></td>\n\t\t</tr>\n\t\t");
        if ctx
            .hooks()
            .has("blog_privacy_selector", None, None)
            .to_bool()
        {
            return unsupported("blog_privacy_selector callbacks");
        }
        self.w("\t\t<tr>\n\t\t\t<th scope=\"row\">Search engine visibility</th>\n\t\t\t<td>\n\t\t\t\t<fieldset>\n\t\t\t\t\t<legend class=\"screen-reader-text\"><span>Search engine visibility</span></legend>\n\t\t\t\t\t\t\t\t\t\t\t<label for=\"blog_public\"><input name=\"blog_public\" type=\"checkbox\" id=\"blog_public\" aria-describedby=\"privacy-desc\" value=\"0\" ");
        // checked( 0, $blog_public ).
        if blog_public == 0 {
            self.w(" checked='checked'");
        }
        self.w(" />\n\t\t\t\t\t\tDiscourage search engines from indexing this site</label>\n\t\t\t\t\t\t<p id=\"privacy-desc\" class=\"description\">It is up to search engines to honor this request.</p>\n\t\t\t\t\t\t\t\t\t</fieldset>\n\t\t\t</td>\n\t\t</tr>\n\t</table>\n\t<p class=\"step\"><input type=\"submit\" name=\"Submit\" id=\"submit\" class=\"button button-large\" value=\"Install WordPress\"  /></p>\n\t<input type=\"hidden\" name=\"language\" value=\"");
        if let Some(language) = request.request_slashed("language") {
            let value = esc_attr(ctx, &language)?;
            self.wb(&value);
        }
        self.w("\" />\n</form>\n\t");
        Ok(())
    }
}

fn sanitize_user(ctx: &mut Ctx, name: &[u8]) -> Result<Vec<u8>> {
    wprs_formatting::slug::sanitize_user::<_, <Ctx as wprs_formatting::utf8::Utf8Context>::Error>(
        ctx, name, true,
    )
    .map_err(|e| e.to_string())
}

/// sanitize_locale_name(): only [A-Za-z0-9_-] remain.
fn sanitize_locale_name(value: &[u8]) -> Vec<u8> {
    value
        .iter()
        .copied()
        .filter(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        .collect()
}

/// wp_download_language_pack() / load_default_textdomain() for a requested
/// locale: only installed packs could load (translations are never
/// downloaded), and non-English setup is not ported.
fn refuse_installed_language(ctx: &mut Ctx, language: &[u8]) -> Result<()> {
    if language.is_empty() {
        return Ok(());
    }
    let installed = crate::login::get_available_languages(ctx)?;
    if installed.iter().any(|l| l == language) {
        return unsupported("installing in an installed non-English locale");
    }
    Ok(())
}

/// wp-admin/install.php.
pub(crate) fn serve(ctx: &mut Ctx, boot: &Arc<Boot>, query: &str) -> Result<Option<Response>> {
    let setup = boot.setup.as_ref().filter(|setup| setup.pending());
    if setup.is_some_and(|setup| setup.site_url_constant) {
        return unsupported("WP_SITEURL and WP_HOME during setup");
    }
    let mut headers = nocache_headers();
    // wp_default_scripts/styles use site_url(), or wp_guess_url() when the
    // siteurl option does not exist yet.
    let base_url = match setup {
        Some(_) => wp_guess_url(ctx)?,
        None => String::from_utf8_lossy(&crate::login::site_url(ctx, "", None)?).into_owned(),
    };
    let version = {
        use wprs_feeds::FeedContext;
        ctx.version().to_string()
    };
    let scripts = wprs_scripts::defaults::scripts(&wprs_scripts::defaults::ScriptData {
        base_url: base_url.clone(),
        version: version.clone(),
        zxcvbn_src: format!("{base_url}/wp-includes/js/zxcvbn.min.js"),
        // admin_url( 'admin-ajax.php', 'relative' ).
        ajax_url: "/wp-admin/admin-ajax.php".into(),
        user_id: 0,
        // userProfileL10n's nonce is empty while installing a single site.
        reset_password_nonce: String::new(),
        site_cookie_path: "/".into(),
        current_user: 0,
        time: 0,
        secure: false,
    })
    .map_err(|e| e.to_string())?;
    let styles = wprs_scripts::defaults::styles(&base_url, &version, false);
    let mut page = Page {
        out: Vec::new(),
        locale: Vec::new(),
        scripts,
        styles,
    };
    let html = (
        "Content-Type".to_string(),
        "text/html; charset=utf-8".to_string(),
    );
    // is_blog_installed().
    let Some(setup) = setup else {
        page.display_header(ctx, "")?;
        let login = crate::login::wp_login_url(ctx)?;
        let login = esc_url(ctx, &login)?;
        page.w("<h1>Already Installed</h1><p>You appear to have already installed WordPress. To reinstall please clear your old database tables first.</p><p class=\"step\"><a href=\"");
        page.wb(&login);
        page.w("\">Log In</a></p></body></html>");
        headers.push(html);
        return Ok(Some(Response {
            status: 200,
            headers,
            body: page.out,
        }));
    };
    let request = Request::read(ctx, query)?;
    let step = request.get.get(&key("step")).map_or(0, Value::to_int);
    let configuration_error = if setup.database.prefix.is_empty() {
        Some(
            "Your <code>wp-config.php</code> file has an empty database table prefix, which is not supported.",
        )
    } else if setup.do_not_upgrade_global_tables {
        Some(
            "The constant <code>DO_NOT_UPGRADE_GLOBAL_TABLES</code> cannot be defined when installing WordPress.",
        )
    } else {
        None
    };
    if let Some(message) = configuration_error {
        page.display_header(ctx, "")?;
        page.w("<h1>Configuration Error</h1><p>");
        page.w(message);
        page.w("</p></body></html>");
        headers.push(html);
        return Ok(Some(Response {
            status: 200,
            headers,
            body: page.out,
        }));
    }
    let language = match request.request_slashed("language") {
        Some(language) if !empty(&language) => sanitize_locale_name(&language),
        _ => Vec::new(),
    };
    page.locale = language.clone();
    let mut scripts_to_print = vec!["jquery"];
    let mut printed_header = false;
    match step {
        0 | 1 => {
            // Step 0: wp_can_install_language_pack() and the translations
            // API never offer a language, so it falls through to step 1.
            if step == 0
                && language.is_empty()
                && !crate::login::get_available_languages(ctx)?.is_empty()
            {
                return unsupported("the installer language chooser");
            }
            refuse_installed_language(ctx, &language)?;
            scripts_to_print.push("user-profile");
            page.display_header(ctx, "")?;
            printed_header = true;
            page.w("<h1>Welcome</h1>\n<p>Welcome to the famous five-minute WordPress installation process! Just fill in the information below and you&#8217;ll be on your way to using the most extendable and powerful personal publishing platform in the world.</p>\n\n<h2>Information needed</h2>\n<p>Please provide the following information. Do not worry, you can always change these settings later.</p>\n\n\t\t");
            page.display_setup_form(ctx, &request, None)?;
        }
        2 => {
            refuse_installed_language(ctx, &language)?;
            scripts_to_print.push("user-profile");
            page.display_header(ctx, "")?;
            printed_header = true;
            let weblog_title = trim(&request.post("weblog_title").unwrap_or_default()).to_vec();
            let user_name = trim(&request.post("user_name").unwrap_or_default()).to_vec();
            let admin_password = request.post("admin_password").unwrap_or_default();
            let admin_password_check = request.post("admin_password2").unwrap_or_default();
            let admin_email = trim(&request.post("admin_email").unwrap_or_default()).to_vec();
            let public = request
                .post("blog_public")
                .map_or(1, |value| Value::String(value).to_int());
            let error = if empty(&user_name) {
                Some("Please provide a valid username.")
            } else if sanitize_user(ctx, &user_name)? != user_name {
                Some("The username you provided has invalid characters.")
            } else if admin_password != admin_password_check {
                Some("Your passwords do not match. Please try again.")
            } else if empty(&admin_email) {
                Some("You must provide an email address.")
            } else if !wprs_formatting::email::is_email(ctx, &admin_email).to_bool() {
                Some(
                    "Sorry, that is not a valid email address. Email addresses look like <code>username@example.com</code>.",
                )
            } else {
                None
            };
            if let Some(error) = error {
                page.display_setup_form(ctx, &request, Some(error))?;
            } else {
                if public != 0 && public != 1 {
                    // blog_public would store (int) $_POST['blog_public'] as given.
                    return unsupported("blog_public values other than 0 and 1");
                }
                let url = wp_guess_url(ctx)?;
                let (_, installed) = install_site(
                    &setup.database,
                    Arc::clone(&boot.mail),
                    &wprs_admin::upgrade::Install {
                        title: &weblog_title,
                        user_name: &user_name,
                        user_email: &admin_email,
                        public: public != 0,
                        password: &admin_password,
                        url: &url,
                        is_ssl: ctx.is_ssl(),
                        force_ssl_admin: setup.force_ssl_admin,
                        language: b"en_US",
                    },
                )?;
                setup.installed.store(true, Ordering::SeqCst);
                if setup.cron {
                    let _guard = setup.runtime.enter();
                    crate::cron::spawn_scheduler(Arc::clone(boot));
                }
                let name = sanitize_user(ctx, &user_name)?;
                let name = crate::login::esc_html(ctx, &name)?;
                page.w("\n<h1>Success!</h1>\n\n<p>WordPress has been installed. Thank you, and enjoy!</p>\n\n<table class=\"form-table install-success\">\n\t<tr>\n\t\t<th>Username</th>\n\t\t<td>");
                page.wb(&name);
                page.w("</td>\n\t</tr>\n\t<tr>\n\t\t<th>Password</th>\n\t\t<td>\n\t\t\t");
                // $result['password'] is never empty; a generated one is shown
                // unless a (blank) confirmation was posted.
                let message = match &installed.generated_password {
                    Some(password) if empty(&admin_password_check) => {
                        page.w("\t\t\t\t<code>");
                        let password = crate::login::esc_html(ctx, password.as_bytes())?;
                        page.wb(&password);
                        page.w("</code><br />\n\t\t\t");
                        "<strong><em>Note that password</em></strong> carefully! It is a <em>random</em> password that was generated just for you."
                    }
                    Some(_) => {
                        "<strong><em>Note that password</em></strong> carefully! It is a <em>random</em> password that was generated just for you."
                    }
                    None => "<em>Your chosen password.</em>",
                };
                page.w("\t\t\t<p>");
                page.w(message);
                page.w("</p>\n\t\t</td>\n\t</tr>\n</table>\n\n<p class=\"step\"><a href=\"");
                let login = crate::login::wp_login_url(ctx)?;
                let login = esc_url(ctx, &login)?;
                page.wb(&login);
                page.w("\">Log In</a></p>\n\n\t\t\t");
            }
        }
        _ => {}
    }
    if !ctx.theme.mobile {
        page.w("<script>var t = document.getElementById('weblog_title'); if (t){ t.focus(); }</script>\n\t");
    }
    let mut out = Vec::new();
    wprs_scripts::print_handles(ctx, &mut page.scripts, &scripts_to_print, &mut out)
        .map_err(|e| e.to_string())?;
    page.wb(&out);
    page.w("<script>\njQuery( function( $ ) {\n\t$( '.hide-if-no-js' ).removeClass( 'hide-if-no-js' );\n} );\n</script>\n</body>\n</html>\n");
    headers.push(if printed_header {
        html
    } else {
        (
            "Content-Type".to_string(),
            "text/html; charset=UTF-8".to_string(),
        )
    });
    Ok(Some(Response {
        status: 200,
        headers,
        body: page.out,
    }))
}

/// Installs a fresh site (schema, wp_install() and the ownership marker) under
/// the empty-database lock; shared by `wprs install` and install.php.
pub(crate) fn install_site(
    database: &wprs_db::DatabaseConfig,
    mail: Arc<wprs_mail::MailConfig>,
    input: &wprs_admin::upgrade::Install<'_>,
) -> Result<(usize, wprs_admin::upgrade::Installed)> {
    let mut hooks = wprs_hooks::Registry::default();
    wprs_options::register_autoload_filter(&mut hooks);
    wprs_formatting::kses::register_defaults(&mut hooks);
    wprs_model::user::register_defaults(&mut hooks);
    wprs_admin::upgrade::register_admin_defaults(&mut hooks);
    let hooks = Arc::new(hooks);
    let mut installed = None;
    let tables = wprs_db::Database::initialize_fresh(database, |database, connection| {
        let mut ctx = Ctx {
            installing: true,
            hooks: wprs_hooks::Hooks::new(Arc::clone(&hooks)),
            mail,
            ..Ctx::new("INSTALL", Arc::new(database), connection)
        };
        let result = (|| {
            // The CLI installer validates the address as the setup screen does.
            if !wprs_formatting::email::is_email(&mut ctx, input.user_email).to_bool() {
                return Err(wprs_model::ModelError::Invalid(
                    "invalid_email",
                    "Sorry, that is not a valid email address.",
                ));
            }
            let done = wprs_admin::upgrade::wp_install(&mut ctx, input)?;
            // SPEC §5.1 ownership marker, written last in the same transaction.
            wprs_options::update(
                &mut ctx,
                "wprs_db_version",
                Value::String(wprs_db::WPRS_DB_VERSION.into()),
                &Value::Bool(false),
            )?;
            Ok(done)
        })();
        let result = match result {
            Ok(done) => {
                installed = Some(done);
                Ok(())
            }
            Err(error) => {
                tracing::error!(%error, "Installer data initialization failed");
                eprintln!("Installation failed: {error}");
                Err(wprs_db::DbError::Query(
                    "Installation failed; data rolled back and no ownership marker was written",
                ))
            }
        };
        (ctx.connection, result)
    })
    .map_err(|error| error.to_string())?;
    let installed = installed.expect("successful installer result");
    Ok((tables, installed))
}
