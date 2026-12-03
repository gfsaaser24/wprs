//! WordPress Multisite & Network Administration API:
//! - `wp-admin/includes/network.php` (7 symbols)
//! - `wp-admin/includes/ms-deprecated.php` (11 symbols)
//! - `wp-admin/includes/ms.php` (33 symbols)

use crate::upgrade_helpers::UpgradeDbContext;
use wprs_hooks::{apply_filters, do_action};
use wprs_php::{Key, PhpArray, Value};

fn k(s: &str) -> Key {
    Key::from_bytes(s.as_bytes().to_vec())
}

fn sv(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn esc_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#039;"),
            c => out.push(c),
        }
    }
    out
}

fn esc_js(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            '"' => out.push_str("&quot;"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c => out.push(c),
        }
    }
    out
}

fn str_from_val(v: &Value) -> String {
    String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
}

fn get_opt_str<C: UpgradeDbContext>(ctx: &mut C, name: &str) -> Result<String, String> {
    let val = wprs_options::get(ctx, name, None).map_err(|e| e.to_string())?;
    Ok(if matches!(val, Value::Bool(false) | Value::Null) {
        String::new()
    } else {
        str_from_val(&val)
    })
}

fn number_format_int(n: i64) -> String {
    let neg = n < 0;
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if neg {
        out.push('-');
    }
    out.chars().rev().collect()
}

fn size_format_mb(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = 1024 * KB;
    const GB: u64 = 1024 * MB;
    if bytes >= GB {
        let g = (bytes as f64) / (GB as f64);
        if (g - g.round()).abs() < 1e-9 {
            format!("{} GB", g.round() as u64)
        } else {
            format!("{g:.0} GB")
        }
    } else if bytes >= MB {
        format!("{} MB", bytes / MB)
    } else if bytes >= KB {
        format!("{} KB", bytes / KB)
    } else {
        format!("{bytes} B")
    }
}

fn sql_quote(s: &str) -> String {
    format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
}

// ============================================================================
// wp-admin/includes/network.php (7 symbols)
// ============================================================================

/// `network_domain_check()` from `wp-admin/includes/network.php`.
pub fn network_domain_check<C: UpgradeDbContext>(ctx: &mut C) -> Result<Value, String> {
    let prefix = ctx.upgrade_prefix().to_string();
    let site_plain = format!("{prefix}site");
    let escaped = site_plain.replace('\\', "\\\\").replace('_', "\\_");
    let exists = ctx
        .upgrade_query_rows(&format!("SHOW TABLES LIKE {}", sql_quote(&escaped)))
        .map_err(|e| format!("{e:?}"))?;
    if exists.is_empty() {
        return Ok(Value::Bool(false));
    }
    let rows = ctx
        .upgrade_query_rows(&format!(
            "SELECT domain FROM `{site_plain}` ORDER BY id ASC LIMIT 1"
        ))
        .map_err(|e| format!("{e:?}"))?;
    Ok(rows
        .first()
        .and_then(|r| r.first())
        .and_then(|(_, v)| v.as_ref())
        .map(|b| Value::String(b.clone()))
        .unwrap_or(Value::Null))
}

/// `allow_subdomain_install()` from `wp-admin/includes/network.php`.
pub fn allow_subdomain_install<C: UpgradeDbContext>(ctx: &mut C) -> Result<bool, String> {
    let home = get_opt_str(ctx, "home")?;
    let after_scheme = home
        .split_once("://")
        .map(|(_, r)| r)
        .unwrap_or(home.as_str());
    let (host_port, path) = match after_scheme.find('/') {
        Some(pos) => (&after_scheme[..pos], &after_scheme[pos..]),
        None => (after_scheme, ""),
    };
    let domain = host_port.split(':').next().unwrap_or("");
    let is_ipv4 = {
        let parts: Vec<&str> = domain.split('.').collect();
        parts.len() == 4
            && parts
                .iter()
                .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
    };
    if !path.is_empty() || domain == "localhost" || is_ipv4 {
        Ok(false)
    } else {
        Ok(true)
    }
}

/// `allow_subdirectory_install()` from `wp-admin/includes/network.php`.
/// Fires filter `allow_subdirectory_install`.
pub fn allow_subdirectory_install<C: UpgradeDbContext>(
    ctx: &mut C,
    allow_const: bool,
) -> Result<bool, String> {
    let filtered = apply_filters(ctx, "allow_subdirectory_install", Value::Bool(false), &[]);
    if filtered.to_bool() {
        return Ok(true);
    }
    if allow_const {
        return Ok(true);
    }
    let posts_tbl = ctx.upgrade_table("posts").map_err(|e| format!("{e:?}"))?;
    let rows = ctx
        .upgrade_query_rows(&format!(
            "SELECT ID FROM {posts_tbl} WHERE post_date < DATE_SUB(NOW(), INTERVAL 1 MONTH) AND post_status = 'publish'"
        ))
        .map_err(|e| format!("{e:?}"))?;
    Ok(rows.is_empty())
}

/// `get_clean_basedomain()` from `wp-admin/includes/network.php`.
pub fn get_clean_basedomain<C: UpgradeDbContext>(ctx: &mut C) -> Result<String, String> {
    let existing = network_domain_check(ctx)?;
    if existing.to_bool() {
        return Ok(str_from_val(&existing));
    }
    let siteurl = get_opt_str(ctx, "siteurl")?;
    let stripped = siteurl
        .strip_prefix("https://")
        .or_else(|| siteurl.strip_prefix("http://"))
        .unwrap_or(&siteurl);
    let domain = match stripped.find('/') {
        Some(pos) if pos > 0 => &stripped[..pos],
        _ => stripped,
    };
    Ok(domain.to_string())
}

/// Configuration for rendering `network_step1()`.
#[derive(Clone, Debug, Default)]
pub struct NetworkStep1Config {
    pub site_name: Option<String>,
    pub admin_email: Option<String>,
    pub subdomain_install: Option<bool>,
    pub error_messages: Vec<String>,
    pub nonce_field: String,
    pub allow_subdirectory_const: bool,
}

/// `network_step1()` from `wp-admin/includes/network.php`.
pub fn network_step1<C: UpgradeDbContext>(
    ctx: &mut C,
    cfg: &NetworkStep1Config,
) -> Result<String, String> {
    let base = get_clean_basedomain(ctx)?;
    let hostname = base
        .strip_suffix(":80")
        .or_else(|| base.strip_suffix(":443"))
        .unwrap_or(&base);
    let blogname = get_opt_str(ctx, "blogname")?;
    let admin_email_opt = get_opt_str(ctx, "admin_email")?;
    let site_name = cfg
        .site_name
        .clone()
        .unwrap_or_else(|| format!("{blogname} Sites"));
    let admin_email = cfg.admin_email.clone().unwrap_or(admin_email_opt);

    let allow_sub = allow_subdomain_install(ctx)?;
    let allow_dir = allow_subdirectory_install(ctx, cfg.allow_subdirectory_const)?;
    let subdomain_install = cfg.subdomain_install.unwrap_or(!allow_dir);

    let mut html = String::from("<form method=\"post\">");
    html.push_str(&cfg.nonce_field);
    if !cfg.error_messages.is_empty() {
        html.push_str("<div class=\"notice error\"><p><strong>Error:</strong> The network could not be created.</p>");
        for msg in &cfg.error_messages {
            html.push_str(&format!("<p>{msg}</p>"));
        }
        html.push_str("</div>");
    }
    html.push_str("<p>Welcome to the Network installation process!</p>");
    html.push_str("<p>Fill in the information below and you&#8217;ll be on your way to creating a network of WordPress sites. Configuration files will be created in the next step.</p>");
    if allow_sub && allow_dir {
        html.push_str("<h3>Addresses of Sites in your Network</h3>");
        html.push_str("<table class=\"form-table\" role=\"presentation\">");
        let sub_chk = if subdomain_install {
            " checked='checked'"
        } else {
            ""
        };
        let dir_chk = if !subdomain_install {
            " checked='checked'"
        } else {
            ""
        };
        html.push_str(&format!(
            "<tr><th><label><input type=\"radio\" name=\"subdomain_install\" value=\"1\"{sub_chk} /> Sub-domains</label></th><td>like <code>site1.{hostname}</code> and <code>site2.{hostname}</code></td></tr>"
        ));
        html.push_str(&format!(
            "<tr><th><label><input type=\"radio\" name=\"subdomain_install\" value=\"0\"{dir_chk} /> Sub-directories</label></th><td>like <code>{hostname}/site1</code> and <code>{hostname}/site2</code></td></tr>"
        ));
        html.push_str("</table>");
    }
    html.push_str("<h3>Network Details</h3><table class=\"form-table\" role=\"presentation\">");
    html.push_str(&format!(
        "<tr><th scope='row'>Server Address</th><td>The internet address of your network will be <code>{hostname}</code>.</td></tr>"
    ));
    html.push_str(&format!(
        "<tr><th scope='row'><label for=\"sitename\">Network Title</label></th><td><input name='sitename' id='sitename' type='text' size='45' value='{}' /></td></tr>",
        esc_html(&site_name)
    ));
    html.push_str(&format!(
        "<tr><th scope='row'><label for=\"email\">Network Admin Email</label></th><td><input name='email' id='email' type='text' size='45' value='{}' /></td></tr>",
        esc_html(&admin_email)
    ));
    html.push_str("</table><p class=\"submit\"><input type=\"submit\" name=\"submit\" id=\"submit\" class=\"button button-primary\" value=\"Install\"  /></p></form>");
    Ok(html)
}

/// Configuration for rendering `network_step2()`.
#[derive(Clone, Debug, Default)]
pub struct NetworkStep2Config {
    pub subdomain_install: bool,
    pub is_multisite: bool,
    pub is_nginx: bool,
    pub abspath: String,
    pub login_url: String,
}

/// `network_step2()` from `wp-admin/includes/network.php`.
pub fn network_step2<C: UpgradeDbContext>(
    ctx: &mut C,
    cfg: &NetworkStep2Config,
) -> Result<String, String> {
    let hostname = get_clean_basedomain(ctx)?;
    let home = get_opt_str(ctx, "home")?;
    let slashed_home = if home.ends_with('/') {
        home.clone()
    } else {
        format!("{home}/")
    };
    let after_scheme = slashed_home
        .split_once("://")
        .map(|(_, r)| r)
        .unwrap_or(slashed_home.as_str());
    let base = match after_scheme.find('/') {
        Some(pos) => &after_scheme[pos..],
        None => "/",
    };
    let sub_str = if cfg.subdomain_install {
        "true"
    } else {
        "false"
    };
    let subdir_match = if cfg.subdomain_install {
        ""
    } else {
        "([_0-9a-zA-Z-]+/)?"
    };
    let subdir_rep_01 = if cfg.subdomain_install { "" } else { "$1" };
    let subdir_rep_12 = if cfg.subdomain_install { "$1" } else { "$2" };

    let mut html = String::new();
    if cfg.is_multisite {
        html.push_str("<p>The original configuration steps are shown here for reference.</p>");
    } else {
        html.push_str("<h3>Enabling the Network</h3>");
    }
    html.push_str("<ol><li>");
    html.push_str(&format!(
        "<textarea id=\"network-wpconfig-rules\" class=\"code\" readonly=\"readonly\" cols=\"100\" rows=\"7\" aria-describedby=\"network-wpconfig-rules-description\">\ndefine( 'MULTISITE', true );\ndefine( 'SUBDOMAIN_INSTALL', {sub_str} );\ndefine( 'DOMAIN_CURRENT_SITE', '{hostname}' );\ndefine( 'PATH_CURRENT_SITE', '{base}' );\ndefine( 'SITE_ID_CURRENT_SITE', 1 );\ndefine( 'BLOG_ID_CURRENT_SITE', 1 );\n</textarea></li>"
    ));
    if cfg.is_nginx {
        html.push_str("<li><p>It seems your network is running with Nginx web server.</p></li>");
    } else {
        let htaccess = format!(
            "RewriteEngine On\nRewriteRule .* - [E=HTTP_AUTHORIZATION:%{{HTTP:Authorization}}]\nRewriteBase {base}\nRewriteRule ^index\\.php$ - [L]\n\n# add a trailing slash to /wp-admin\nRewriteRule ^{subdir_match}wp-admin$ {subdir_rep_01}wp-admin/ [R=301,L]\n\nRewriteCond %{{REQUEST_FILENAME}} -f [OR]\nRewriteCond %{{REQUEST_FILENAME}} -d\nRewriteRule ^ - [L]\nRewriteRule ^{subdir_match}(wp-(content|admin|includes).*) {subdir_rep_12} [L]\nRewriteRule ^{subdir_match}(.*\\.php)$ {subdir_rep_12} [L]\nRewriteRule . index.php [L]\n"
        );
        html.push_str(&format!(
            "<li><textarea id=\"network-htaccess-rules\" class=\"code\" readonly=\"readonly\" cols=\"100\" rows=\"{}\">{}</textarea></li>",
            htaccess.matches('\n').count() + 1,
            esc_html(&htaccess)
        ));
    }
    html.push_str("</ol>");
    if !cfg.is_multisite {
        html.push_str(&format!(
            "<p>Once you complete these steps, your network is enabled and configured. You will have to log in again. <a href=\"{}\">Log In</a></p>",
            esc_html(&cfg.login_url)
        ));
    }
    Ok(html)
}

// ============================================================================
// wp-admin/includes/ms-deprecated.php (11 symbols)
// ============================================================================

/// `wpmu_menu()` from `wp-admin/includes/ms-deprecated.php`.
pub fn wpmu_menu() {}

/// `wpmu_checkAvailableSpace()` from `wp-admin/includes/ms-deprecated.php`.
pub fn wpmu_check_available_space(
    upload_space_check_disabled: bool,
    space_allowed_mb: i64,
    space_used_mb: f64,
) -> Result<(), String> {
    if upload_space_check_disabled {
        return Ok(());
    }
    if (space_allowed_mb as f64) - space_used_mb <= 0.0 {
        let alloc = size_format_mb((space_allowed_mb.max(0) as u64) * 1024 * 1024);
        return Err(format!(
            "Sorry, you have used your space allocation of {alloc}. Please delete some files to upload more files."
        ));
    }
    Ok(())
}

/// `mu_options()` from `wp-admin/includes/ms-deprecated.php`.
pub fn mu_options(options: Value) -> Value {
    options
}

/// `activate_sitewide_plugin()` from `wp-admin/includes/ms-deprecated.php`.
pub fn activate_sitewide_plugin() -> bool {
    false
}

/// `deactivate_sitewide_plugin()` from `wp-admin/includes/ms-deprecated.php`.
pub fn deactivate_sitewide_plugin(_plugin: Option<&str>) {}

/// `is_wpmu_sitewide_plugin()` from `wp-admin/includes/ms-deprecated.php`.
pub fn is_wpmu_sitewide_plugin(plugin_file_contents: &str) -> bool {
    let head = if plugin_file_contents.len() > 8192 {
        &plugin_file_contents[..8192]
    } else {
        plugin_file_contents
    };
    for line in head.lines() {
        let cleaned = line
            .trim()
            .trim_start_matches("/*")
            .trim_start_matches('*')
            .trim();
        if let Some(rest) = cleaned.strip_prefix("Network:") {
            return rest
                .trim_end_matches("*/")
                .trim()
                .eq_ignore_ascii_case("true");
        }
    }
    false
}

/// `get_site_allowed_themes()` from `wp-admin/includes/ms-deprecated.php`.
/// Delegates to `array_map( 'intval', WP_Theme::get_allowed_on_network() )`:
/// when `allowedthemes` site option is unset (`false`), PHP `(array) false` is
/// `[0 => false]` which `intval` maps to `[0 => 0]`.
pub fn get_site_allowed_themes<C: UpgradeDbContext>(ctx: &mut C) -> Result<PhpArray, String> {
    let raw = wprs_options::get(ctx, "allowedthemes", None).map_err(|e| e.to_string())?;
    let mut out = PhpArray::new();
    match raw {
        Value::Array(arr) => {
            for (key, val) in arr.iter() {
                out.insert(key.clone(), Value::Int(val.to_int()));
            }
        }
        other => {
            out.insert(Key::Int(0), Value::Int(other.to_int()));
        }
    }
    Ok(out)
}

/// `wpmu_get_blog_allowedthemes()` from `wp-admin/includes/ms-deprecated.php`.
/// Delegates to `array_map( 'intval', WP_Theme::get_allowed_on_site( $blog_id ) )`,
/// which defaults unset `allowedthemes` to `array()`.
pub fn wpmu_get_blog_allowedthemes<C: UpgradeDbContext>(
    ctx: &mut C,
    _blog_id: i64,
) -> Result<PhpArray, String> {
    let raw = wprs_options::get(ctx, "allowedthemes", None).map_err(|e| e.to_string())?;
    let mut out = PhpArray::new();
    if let Value::Array(arr) = raw {
        for (key, val) in arr.iter() {
            out.insert(key.clone(), Value::Int(val.to_int()));
        }
    }
    Ok(out)
}

/// `ms_deprecated_blogs_file()` from `wp-admin/includes/ms-deprecated.php`.
pub fn ms_deprecated_blogs_file() {}

/// `install_global_terms()` from `wp-admin/includes/ms-deprecated.php`.
pub fn install_global_terms() {}

/// `sync_category_tag_slugs()` from `wp-admin/includes/ms-deprecated.php`.
pub fn sync_category_tag_slugs(term: Value, _taxonomy: &str) -> Value {
    term
}

// ============================================================================
// wp-admin/includes/ms.php (33 symbols: 23 functions + 10 hooks)
// ============================================================================

/// Quota context for multisite upload-space helpers.
#[derive(Clone, Debug)]
pub struct QuotaConfig {
    pub upload_space_check_disabled: bool,
    pub space_allowed_mb: i64,
    pub space_used_mb: f64,
    pub fileupload_maxk: i64,
    pub wp_importing: bool,
}

impl Default for QuotaConfig {
    fn default() -> Self {
        Self {
            upload_space_check_disabled: false,
            space_allowed_mb: 100,
            space_used_mb: 0.0,
            fileupload_maxk: 1500,
            wp_importing: false,
        }
    }
}

impl QuotaConfig {
    pub fn upload_space_available_bytes(&self) -> i64 {
        if self.upload_space_check_disabled {
            return i64::MAX;
        }
        let allowed_bytes = (self.space_allowed_mb as f64) * 1024.0 * 1024.0;
        let used_bytes = self.space_used_mb * 1024.0 * 1024.0;
        (allowed_bytes - used_bytes).max(0.0) as i64
    }
}

/// `upload_is_user_over_quota()` from `wp-admin/includes/ms.php`.
pub fn upload_is_user_over_quota(
    cfg: &QuotaConfig,
    display_message: bool,
) -> (bool, Option<String>) {
    if cfg.upload_space_check_disabled {
        return (false, None);
    }
    if (cfg.space_allowed_mb as f64) - cfg.space_used_mb < 0.0 {
        let msg = if display_message {
            let alloc = size_format_mb((cfg.space_allowed_mb.max(0) as u64) * 1024 * 1024);
            Some(format!(
                "Sorry, you have used your space allocation of {alloc}. Please delete some files to upload more files."
            ))
        } else {
            None
        };
        (true, msg)
    } else {
        (false, None)
    }
}

/// `check_upload_size()` from `wp-admin/includes/ms.php`.
pub fn check_upload_size(cfg: &QuotaConfig, mut file: PhpArray, file_size_bytes: i64) -> PhpArray {
    if cfg.upload_space_check_disabled || cfg.wp_importing {
        return file;
    }
    let existing_err = file.get(&k("error")).map(Value::to_int).unwrap_or(0);
    if existing_err > 0 {
        return file;
    }
    let space_left = cfg.upload_space_available_bytes();
    if space_left < file_size_bytes {
        let needed_kb = ((file_size_bytes - space_left) as f64 / 1024.0).round() as i64;
        file.insert(
            k("error"),
            sv(&format!(
                "Not enough space to upload. {} KB needed.",
                number_format_int(needed_kb)
            )),
        );
    }
    if file_size_bytes > 1024 * cfg.fileupload_maxk {
        file.insert(
            k("error"),
            sv(&format!(
                "This file is too big. Files must be less than {} KB in size.",
                cfg.fileupload_maxk
            )),
        );
    }
    if upload_is_user_over_quota(cfg, false).0 {
        file.insert(
            k("error"),
            sv("You have used your space quota. Please delete files before uploading."),
        );
    }
    file
}

/// `wpmu_delete_blog()` from `wp-admin/includes/ms.php`.
/// Fires `delete_blog` and `deleted_blog` actions when not dropping the main site.
pub fn wpmu_delete_blog<C: UpgradeDbContext>(
    ctx: &mut C,
    blog_id: i64,
    mut drop: bool,
) -> Result<(), String> {
    if blog_id == 1 {
        drop = false;
    }
    if !drop {
        do_action(
            ctx,
            "delete_blog",
            &[Value::Int(blog_id), Value::Bool(false)],
        );
        do_action(
            ctx,
            "deleted_blog",
            &[Value::Int(blog_id), Value::Bool(false)],
        );
    }
    Ok(())
}

/// `wpmu_delete_user()` from `wp-admin/includes/ms.php`.
/// Fires `wpmu_delete_user` and `deleted_user` actions.
pub fn wpmu_delete_user<C: UpgradeDbContext>(
    ctx: &mut C,
    id: i64,
    super_admins: &[String],
) -> Result<bool, String> {
    if id <= 0 {
        return Ok(false);
    }
    let users_tbl = ctx.upgrade_table("users").map_err(|e| format!("{e:?}"))?;
    let rows = ctx
        .upgrade_query_rows(&format!(
            "SELECT ID, user_login FROM {users_tbl} WHERE ID = {id} LIMIT 1"
        ))
        .map_err(|e| format!("{e:?}"))?;
    let Some(row) = rows.first() else {
        return Ok(false);
    };
    let login = row
        .iter()
        .find(|(c, _)| c == "user_login")
        .and_then(|(_, v)| v.as_ref())
        .map(|b| String::from_utf8_lossy(b).into_owned())
        .unwrap_or_default();
    if super_admins.iter().any(|s| s == &login) {
        return Ok(false);
    }
    let user_val = Value::Int(id);
    do_action(ctx, "wpmu_delete_user", &[Value::Int(id), user_val.clone()]);

    let posts_tbl = ctx.upgrade_table("posts").map_err(|e| format!("{e:?}"))?;
    let _ = ctx
        .upgrade_execute(&format!("DELETE FROM {posts_tbl} WHERE post_author = {id}"))
        .map_err(|e| format!("{e:?}"))?;
    let links_tbl = ctx.upgrade_table("links").map_err(|e| format!("{e:?}"))?;
    let _ = ctx
        .upgrade_execute(&format!("DELETE FROM {links_tbl} WHERE link_owner = {id}"))
        .map_err(|e| format!("{e:?}"))?;
    let usermeta_tbl = ctx
        .upgrade_table("usermeta")
        .map_err(|e| format!("{e:?}"))?;
    let _ = ctx
        .upgrade_execute(&format!("DELETE FROM {usermeta_tbl} WHERE user_id = {id}"))
        .map_err(|e| format!("{e:?}"))?;
    let _ = ctx
        .upgrade_execute(&format!("DELETE FROM {users_tbl} WHERE ID = {id}"))
        .map_err(|e| format!("{e:?}"))?;
    do_action(
        ctx,
        "deleted_user",
        &[Value::Int(id), Value::Null, user_val],
    );
    Ok(true)
}

/// `display_space_usage()` from `wp-admin/includes/ms.php`.
pub fn display_space_usage(space_allowed_mb: i64, space_used_mb: f64) -> String {
    let percent_used = if space_allowed_mb > 0 {
        ((space_used_mb / (space_allowed_mb as f64)) * 100.0).round() as i64
    } else {
        0
    };
    let space = size_format_mb((space_allowed_mb.max(0) as u64) * 1024 * 1024);
    format!(
        "\t<strong>\n\tUsed: {}% of {space}\t</strong>\n\t",
        number_format_int(percent_used)
    )
}

/// `fix_import_form_size()` from `wp-admin/includes/ms.php`.
pub fn fix_import_form_size(cfg: &QuotaConfig, size: i64) -> i64 {
    if upload_is_user_over_quota(cfg, false).0 {
        return 0;
    }
    size.min(cfg.upload_space_available_bytes())
}

/// `upload_space_setting()` from `wp-admin/includes/ms.php`.
pub fn upload_space_setting(quota: Option<&str>) -> String {
    let q = match quota {
        Some(v) if !v.is_empty() && v != "0" => v,
        _ => "",
    };
    format!(
        "\t<tr>\n\t\t<th><label for=\"blog-upload-space-number\">Site Upload Space Quota</label></th>\n\t\t<td>\n\t\t\t<input type=\"number\" step=\"1\" min=\"0\" style=\"width: 100px\"\n\t\t\t\tname=\"option[blog_upload_space]\" id=\"blog-upload-space-number\"\n\t\t\t\taria-describedby=\"blog-upload-space-desc\" value=\"{}\" />\n\t\t\t<span id=\"blog-upload-space-desc\"><span class=\"screen-reader-text\">\n\t\t\t\tSize in megabytes\t\t\t</span> MB (Leave blank for network default)</span>\n\t\t</td>\n\t</tr>\n\t",
        esc_html(q)
    )
}

/// `refresh_user_details()` from `wp-admin/includes/ms.php`.
pub fn refresh_user_details<C: UpgradeDbContext>(ctx: &mut C, id: i64) -> Result<Value, String> {
    if id <= 0 {
        return Ok(Value::Bool(false));
    }
    let users_tbl = ctx.upgrade_table("users").map_err(|e| format!("{e:?}"))?;
    let rows = ctx
        .upgrade_query_rows(&format!(
            "SELECT ID FROM {users_tbl} WHERE ID = {id} LIMIT 1"
        ))
        .map_err(|e| format!("{e:?}"))?;
    if rows.is_empty() {
        return Ok(Value::Bool(false));
    }
    Ok(Value::Int(id))
}

const LANG_CODES: &[(&str, &str)] = &[
    ("aa", "Afar"),
    ("ab", "Abkhazian"),
    ("af", "Afrikaans"),
    ("ak", "Akan"),
    ("sq", "Albanian"),
    ("am", "Amharic"),
    ("ar", "Arabic"),
    ("an", "Aragonese"),
    ("hy", "Armenian"),
    ("as", "Assamese"),
    ("av", "Avaric"),
    ("ae", "Avestan"),
    ("ay", "Aymara"),
    ("az", "Azerbaijani"),
    ("ba", "Bashkir"),
    ("bm", "Bambara"),
    ("eu", "Basque"),
    ("be", "Belarusian"),
    ("bn", "Bengali"),
    ("bh", "Bihari"),
    ("bi", "Bislama"),
    ("bs", "Bosnian"),
    ("br", "Breton"),
    ("bg", "Bulgarian"),
    ("my", "Burmese"),
    ("ca", "Catalan; Valencian"),
    ("ch", "Chamorro"),
    ("ce", "Chechen"),
    ("zh", "Chinese"),
    (
        "cu",
        "Church Slavic; Old Slavonic; Church Slavonic; Old Bulgarian; Old Church Slavonic",
    ),
    ("cv", "Chuvash"),
    ("kw", "Cornish"),
    ("co", "Corsican"),
    ("cr", "Cree"),
    ("cs", "Czech"),
    ("da", "Danish"),
    ("dv", "Divehi; Dhivehi; Maldivian"),
    ("nl", "Dutch; Flemish"),
    ("dz", "Dzongkha"),
    ("en", "English"),
    ("eo", "Esperanto"),
    ("et", "Estonian"),
    ("ee", "Ewe"),
    ("fo", "Faroese"),
    ("fj", "Fijjian"),
    ("fi", "Finnish"),
    ("fr", "French"),
    ("fy", "Western Frisian"),
    ("ff", "Fulah"),
    ("ka", "Georgian"),
    ("de", "German"),
    ("gd", "Gaelic; Scottish Gaelic"),
    ("ga", "Irish"),
    ("gl", "Galician"),
    ("gv", "Manx"),
    ("el", "Greek, Modern"),
    ("gn", "Guarani"),
    ("gu", "Gujarati"),
    ("ht", "Haitian; Haitian Creole"),
    ("ha", "Hausa"),
    ("he", "Hebrew"),
    ("hz", "Herero"),
    ("hi", "Hindi"),
    ("ho", "Hiri Motu"),
    ("hu", "Hungarian"),
    ("ig", "Igbo"),
    ("is", "Icelandic"),
    ("io", "Ido"),
    ("ii", "Sichuan Yi"),
    ("iu", "Inuktitut"),
    ("ie", "Interlingue"),
    (
        "ia",
        "Interlingua (International Auxiliary Language Association)",
    ),
    ("id", "Indonesian"),
    ("ik", "Inupiaq"),
    ("it", "Italian"),
    ("jv", "Javanese"),
    ("ja", "Japanese"),
    ("kl", "Kalaallisut; Greenlandic"),
    ("kn", "Kannada"),
    ("ks", "Kashmiri"),
    ("kr", "Kanuri"),
    ("kk", "Kazakh"),
    ("km", "Central Khmer"),
    ("ki", "Kikuyu; Gikuyu"),
    ("rw", "Kinyarwanda"),
    ("ky", "Kirghiz; Kyrgyz"),
    ("kv", "Komi"),
    ("kg", "Kongo"),
    ("ko", "Korean"),
    ("kj", "Kuanyama; Kwanyama"),
    ("ku", "Kurdish"),
    ("lo", "Lao"),
    ("la", "Latin"),
    ("lv", "Latvian"),
    ("li", "Limburgan; Limburger; Limburgish"),
    ("ln", "Lingala"),
    ("lt", "Lithuanian"),
    ("lb", "Luxembourgish; Letzeburgesch"),
    ("lu", "Luba-Katanga"),
    ("lg", "Ganda"),
    ("mk", "Macedonian"),
    ("mh", "Marshallese"),
    ("ml", "Malayalam"),
    ("mi", "Maori"),
    ("mr", "Marathi"),
    ("ms", "Malay"),
    ("mg", "Malagasy"),
    ("mt", "Maltese"),
    ("mo", "Moldavian"),
    ("mn", "Mongolian"),
    ("na", "Nauru"),
    ("nv", "Navajo; Navaho"),
    ("nr", "Ndebele, South; South Ndebele"),
    ("nd", "Ndebele, North; North Ndebele"),
    ("ng", "Ndonga"),
    ("ne", "Nepali"),
    ("nn", "Norwegian Nynorsk; Nynorsk, Norwegian"),
    ("nb", "Bokmål, Norwegian, Norwegian Bokmål"),
    ("no", "Norwegian"),
    ("ny", "Chichewa; Chewa; Nyanja"),
    ("oc", "Occitan, Provençal"),
    ("oj", "Ojibwa"),
    ("or", "Oriya"),
    ("om", "Oromo"),
    ("os", "Ossetian; Ossetic"),
    ("pa", "Panjabi; Punjabi"),
    ("fa", "Persian"),
    ("pi", "Pali"),
    ("pl", "Polish"),
    ("pt", "Portuguese"),
    ("ps", "Pushto"),
    ("qu", "Quechua"),
    ("rm", "Romansh"),
    ("ro", "Romanian"),
    ("rn", "Rundi"),
    ("ru", "Russian"),
    ("sg", "Sango"),
    ("sa", "Sanskrit"),
    ("sr", "Serbian"),
    ("hr", "Croatian"),
    ("si", "Sinhala; Sinhalese"),
    ("sk", "Slovak"),
    ("sl", "Slovenian"),
    ("se", "Northern Sami"),
    ("sm", "Samoan"),
    ("sn", "Shona"),
    ("sd", "Sindhi"),
    ("so", "Somali"),
    ("st", "Sotho, Southern"),
    ("es", "Spanish; Castilian"),
    ("sc", "Sardinian"),
    ("ss", "Swati"),
    ("su", "Sundanese"),
    ("sw", "Swahili"),
    ("sv", "Swedish"),
    ("ty", "Tahitian"),
    ("ta", "Tamil"),
    ("tt", "Tatar"),
    ("te", "Telugu"),
    ("tg", "Tajik"),
    ("tl", "Tagalog"),
    ("th", "Thai"),
    ("bo", "Tibetan"),
    ("ti", "Tigrinya"),
    ("to", "Tonga (Tonga Islands)"),
    ("tn", "Tswana"),
    ("ts", "Tsonga"),
    ("tk", "Turkmen"),
    ("tr", "Turkish"),
    ("tw", "Twi"),
    ("ug", "Uighur; Uyghur"),
    ("uk", "Ukrainian"),
    ("ur", "Urdu"),
    ("uz", "Uzbek"),
    ("ve", "Venda"),
    ("vi", "Vietnamese"),
    ("vo", "Volapük"),
    ("cy", "Welsh"),
    ("wa", "Walloon"),
    ("wo", "Wolof"),
    ("xh", "Xhosa"),
    ("yi", "Yiddish"),
    ("yo", "Yoruba"),
    ("za", "Zhuang; Chuang"),
    ("zu", "Zulu"),
];

/// `format_code_lang()` from `wp-admin/includes/ms.php`.
/// Fires filter `lang_codes`.
pub fn format_code_lang<C: UpgradeDbContext>(ctx: &mut C, code: &str) -> String {
    let prefix_bytes: Vec<u8> = code.as_bytes().iter().take(2).copied().collect();
    let short = String::from_utf8_lossy(&prefix_bytes).to_ascii_lowercase();
    let mut map = PhpArray::new();
    for &(c, name) in LANG_CODES {
        map.insert(k(c), sv(name));
    }
    let filtered = apply_filters(ctx, "lang_codes", Value::Array(map), &[sv(&short)]);
    if let Value::Array(arr) = filtered
        && let Some(val) = arr.get(&k(&short))
    {
        return str_from_val(val);
    }
    short
}

/// Site summary for `_access_denied_splash()` and `choose_primary_blog()`.
#[derive(Clone, Debug)]
pub struct UserBlogSummary {
    pub userblog_id: i64,
    pub blogname: String,
    pub admin_url: String,
    pub home_url: String,
}

/// `_access_denied_splash()` from `wp-admin/includes/ms.php`.
pub fn access_denied_splash(
    is_logged_in: bool,
    is_network_admin: bool,
    current_blog_id: i64,
    blog_name: &str,
    blogs: &[UserBlogSummary],
) -> Option<String> {
    if !is_logged_in || is_network_admin {
        return None;
    }
    if blogs.iter().any(|b| b.userblog_id == current_blog_id) {
        return None;
    }
    if blogs.is_empty() {
        return Some(format!(
            "You attempted to access the \"{blog_name}\" dashboard, but you do not currently have privileges on this site. If you believe you should be able to access the \"{blog_name}\" dashboard, please contact your network administrator."
        ));
    }
    let mut out = format!(
        "<p>You attempted to access the \"{blog_name}\" dashboard, but you do not currently have privileges on this site. If you believe you should be able to access the \"{blog_name}\" dashboard, please contact your network administrator.</p><p>If you reached this screen by accident and meant to visit one of your own sites, here are some shortcuts to help you find your way.</p><h3>Your Sites</h3><table>"
    );
    for b in blogs {
        out.push_str(&format!(
            "<tr><td>{}</td><td><a href=\"{}\">Visit Dashboard</a> | <a href=\"{}\">View Site</a></td></tr>",
            b.blogname,
            esc_html(&b.admin_url),
            esc_html(&b.home_url)
        ));
    }
    out.push_str("</table>");
    Some(out)
}

/// `check_import_new_users()` from `wp-admin/includes/ms.php`.
pub fn check_import_new_users(can_manage_network_users: bool, _permission: &str) -> bool {
    can_manage_network_users
}

fn selected_attr(a: &str, b: &str) -> &'static str {
    if a == b { " selected='selected'" } else { "" }
}

/// `mu_dropdown_languages()` from `wp-admin/includes/ms.php`.
/// Fires filter `mu_dropdown_languages`.
pub fn mu_dropdown_languages<C: UpgradeDbContext>(
    ctx: &mut C,
    lang_files: &[String],
    current: &str,
) -> String {
    let mut flag = false;
    let mut entries: Vec<(String, String)> = Vec::new();
    for val in lang_files {
        let base = val.rsplit('/').next().unwrap_or(val);
        let code_lang = base.strip_suffix(".mo").unwrap_or(base);
        if code_lang == "en_US" {
            flag = true;
            let opt = format!(
                "<option value=\"{}\"{}> American English</option>",
                esc_html(code_lang),
                selected_attr(current, code_lang)
            );
            entries.push(("American English".to_string(), opt));
        } else if code_lang == "en_GB" {
            flag = true;
            let opt = format!(
                "<option value=\"{}\"{}> British English</option>",
                esc_html(code_lang),
                selected_attr(current, code_lang)
            );
            entries.push(("British English".to_string(), opt));
        } else {
            let translated = format_code_lang(ctx, code_lang);
            let opt = format!(
                "<option value=\"{}\"{}> {}</option>",
                esc_html(code_lang),
                selected_attr(current, code_lang),
                esc_html(&translated)
            );
            entries.push((translated, opt));
        }
    }
    if !flag {
        entries.push((
            "0".to_string(),
            format!(
                "<option value=\"\"{}>English</option>",
                selected_attr(current, "")
            ),
        ));
    }
    let mut dedup: Vec<(String, String)> = Vec::new();
    for (label, opt) in entries {
        if let Some(slot) = dedup.iter_mut().find(|(k, _)| k == &label) {
            slot.1 = opt;
        } else {
            dedup.push((label, opt));
        }
    }
    dedup.sort_by_key(|a| a.0.to_ascii_lowercase());

    let mut php_out = PhpArray::new();
    for (label, opt) in &dedup {
        if label == "0" {
            php_out.insert(Key::Int(0), sv(opt));
        } else {
            php_out.insert(k(label), sv(opt));
        }
    }
    let mut php_files = PhpArray::new();
    for (i, f) in lang_files.iter().enumerate() {
        php_files.insert(Key::Int(i as i64), sv(f));
    }
    let filtered = apply_filters(
        ctx,
        "mu_dropdown_languages",
        Value::Array(php_out),
        &[Value::Array(php_files), sv(current)],
    );
    let mut parts = Vec::new();
    if let Value::Array(arr) = filtered {
        for (_, v) in arr.iter() {
            parts.push(str_from_val(v));
        }
    }
    parts.join("\n\t")
}

/// `site_admin_notice()` from `wp-admin/includes/ms.php`.
pub fn site_admin_notice(
    can_upgrade_network: bool,
    pagenow: &str,
    wpmu_upgrade_site: i64,
    wp_db_version: i64,
    upgrade_url: &str,
) -> Option<String> {
    if !can_upgrade_network || pagenow == "upgrade.php" {
        return None;
    }
    if wpmu_upgrade_site != wp_db_version {
        return Some(format!(
            "<div class=\"notice notice-warning update-nag inline\">Thank you for updating! Please visit the <a href=\"{}\">Upgrade Network</a> page to update all your sites.</div>",
            esc_html(upgrade_url)
        ));
    }
    None
}

/// `avoid_blog_page_permalink_collision()` from `wp-admin/includes/ms.php`.
pub fn avoid_blog_page_permalink_collision(
    mut data: PhpArray,
    is_subdomain: bool,
    is_main_site: bool,
    existing_blognames: &[String],
) -> PhpArray {
    if is_subdomain || !is_main_site {
        return data;
    }
    let post_type = data
        .get(&k("post_type"))
        .map(str_from_val)
        .unwrap_or_default();
    if post_type != "page" {
        return data;
    }
    let post_name = data
        .get(&k("post_name"))
        .map(str_from_val)
        .unwrap_or_default();
    if post_name.is_empty() {
        return data;
    }
    let post_parent = data.get(&k("post_parent")).map(Value::to_int).unwrap_or(0);
    if post_parent != 0 {
        return data;
    }
    let mut candidate = post_name.clone();
    let mut c = 0;
    while c < 10 && existing_blognames.iter().any(|b| b == &candidate) {
        c += 1;
        candidate.push_str(&c.to_string());
    }
    if candidate != post_name {
        data.insert(k("post_name"), sv(&candidate));
    }
    data
}

/// `choose_primary_blog()` from `wp-admin/includes/ms.php`.
pub fn choose_primary_blog(blogs: &[UserBlogSummary], primary_blog: i64) -> String {
    let mut out = String::from(
        "<table class=\"form-table\" role=\"presentation\">\n<tr>\n\t<th scope=\"row\"><label for=\"primary_blog\">Primary Site</label></th>\n\t<td>\n",
    );
    if blogs.len() > 1 {
        out.push_str("<select name=\"primary_blog\" id=\"primary_blog\">");
        for b in blogs {
            let sel = if b.userblog_id == primary_blog {
                " selected='selected'"
            } else {
                ""
            };
            out.push_str(&format!(
                "<option value=\"{}\"{sel}>{}</option>",
                b.userblog_id,
                esc_html(&b.home_url)
            ));
        }
        out.push_str("</select>");
    } else if let Some(b) = blogs.first() {
        out.push_str(&esc_html(&b.home_url));
    } else {
        out.push_str("Not available");
    }
    out.push_str("\n\t</td>\n</tr>\n</table>\n");
    out
}

/// `can_edit_network()` from `wp-admin/includes/ms.php`.
/// Fires filter `can_edit_network`.
pub fn can_edit_network<C: UpgradeDbContext>(
    ctx: &mut C,
    current_network_id: i64,
    network_id: i64,
) -> bool {
    let result = current_network_id == network_id;
    apply_filters(
        ctx,
        "can_edit_network",
        Value::Bool(result),
        &[Value::Int(network_id)],
    )
    .to_bool()
}

/// `_thickbox_path_admin_subfolder()` from `wp-admin/includes/ms.php`.
pub fn thickbox_path_admin_subfolder(relative_url: &str) -> String {
    format!(
        "<script>\nvar tb_pathToImage = \"{}\";\n</script>\n",
        esc_js(relative_url)
    )
}

/// `confirm_delete_users()` from `wp-admin/includes/ms.php`.
/// Fires `users_have_additional_content` filter and `delete_user_form` action.
pub fn confirm_delete_users<C: UpgradeDbContext>(
    ctx: &mut C,
    users: &[i64],
    current_user_id: i64,
    super_admins: &[String],
) -> Result<(bool, String), String> {
    if users.is_empty() {
        return Ok((false, String::new()));
    }
    let users_tbl = ctx.upgrade_table("users").map_err(|e| format!("{e:?}"))?;
    let mut html = String::from("<h1>Delete Users</h1>");
    if users.len() == 1 {
        html.push_str("<p>You have chosen to delete the user from all networks and sites.</p>");
    } else {
        html.push_str(
            "<p>You have chosen to delete the following users from all networks and sites.</p>",
        );
    }
    html.push_str("<form action=\"users.php?action=dodelete\" method=\"post\" class=\"delete-and-reassign-users-form\"><input type=\"hidden\" name=\"dodelete\" /><table class=\"form-table\" role=\"presentation\">");

    for &uid in users {
        if uid <= 0 {
            continue;
        }
        let rows = ctx
            .upgrade_query_rows(&format!(
                "SELECT user_login FROM {users_tbl} WHERE ID = {uid} LIMIT 1"
            ))
            .map_err(|e| format!("{e:?}"))?;
        let login = rows
            .first()
            .and_then(|r| r.first())
            .and_then(|(_, v)| v.as_ref())
            .map(|b| String::from_utf8_lossy(b).into_owned())
            .unwrap_or_default();
        if super_admins.iter().any(|s| s == &login) {
            return Err(format!(
                "Warning! User cannot be deleted. The user <em>{}</em> is a network administrator.",
                esc_html(&login)
            ));
        }
        let mut uid_arr = PhpArray::new();
        uid_arr.insert(Key::Int(0), Value::Int(uid));
        let _has_extra = apply_filters(
            ctx,
            "users_have_additional_content",
            Value::Bool(false),
            &[Value::Array(uid_arr)],
        )
        .to_bool();
        html.push_str(&format!(
            "<tr><th scope=\"row\">{}<input type=\"hidden\" name=\"user[]\" value=\"{uid}\" />\n</th><td><p>User has no sites or content and will be deleted.</p></td></tr>",
            esc_html(&login)
        ));
    }

    html.push_str("</table>");
    let mut users_php = PhpArray::new();
    for (i, &u) in users.iter().enumerate() {
        users_php.insert(Key::Int(i as i64), Value::Int(u));
    }
    do_action(
        ctx,
        "delete_user_form",
        &[Value::Int(current_user_id), Value::Array(users_php)],
    );
    if users.len() == 1 {
        html.push_str(
            "<p>Once you hit &#8220;Confirm Deletion&#8221;, the user will be permanently removed.</p>",
        );
    } else {
        html.push_str(
            "<p>Once you hit &#8220;Confirm Deletion&#8221;, these users will be permanently removed.</p>",
        );
    }
    html.push_str("</form>");
    Ok((true, html))
}

/// `network_settings_add_js()` from `wp-admin/includes/ms.php`.
pub fn network_settings_add_js() -> String {
    "\t\n<script>\njQuery( function($) {\n\tvar languageSelect = $( '#WPLANG' );\n\t$( 'form' ).on( 'submit', function() {\n\t\t/*\n\t\t * Don't show a spinner for English and installed languages,\n\t\t * as there is nothing to download.\n\t\t */\n\t\tif ( ! languageSelect.find( 'option:selected' ).data( 'installed' ) ) {\n\t\t\t$( '#submit', this ).after( '<span class=\"spinner language-install-spinner is-active\" />' );\n\t\t}\n\t});\n} );\n</script>\n\t".to_string()
}

/// `network_edit_site_nav()` from `wp-admin/includes/ms.php`.
/// Fires filter `network_edit_site_nav_links`.
pub fn network_edit_site_nav<C: UpgradeDbContext>(
    ctx: &mut C,
    blog_id: i64,
    selected: &str,
    pagenow: &str,
    network_admin_base: &str,
    can_manage_sites: bool,
) -> String {
    let mut default_links = PhpArray::new();
    for (id, label, url, cap) in [
        ("site-info", "Info", "site-info.php", "manage_sites"),
        ("site-users", "Users", "site-users.php", "manage_sites"),
        ("site-themes", "Themes", "site-themes.php", "manage_sites"),
        (
            "site-settings",
            "Settings",
            "site-settings.php",
            "manage_sites",
        ),
    ] {
        let mut item = PhpArray::new();
        item.insert(k("label"), sv(label));
        item.insert(k("url"), sv(url));
        item.insert(k("cap"), sv(cap));
        default_links.insert(k(id), Value::Array(item));
    }
    let filtered = apply_filters(
        ctx,
        "network_edit_site_nav_links",
        Value::Array(default_links),
        &[],
    );

    let mut screen_links = Vec::new();
    if let Value::Array(links) = filtered {
        for (lid, lval) in links.iter() {
            let link_id = match lid {
                Key::String(s) => String::from_utf8_lossy(s).into_owned(),
                Key::Int(i) => i.to_string(),
            };
            let Value::Array(link) = lval else {
                continue;
            };
            if !can_manage_sites {
                continue;
            }
            let label = link.get(&k("label")).map(str_from_val).unwrap_or_default();
            let rel_url = link.get(&k("url")).map(str_from_val).unwrap_or_default();
            let is_active = selected == link_id || rel_url == pagenow;
            let classes = if is_active {
                "nav-tab nav-tab-active"
            } else {
                "nav-tab"
            };
            let aria = if is_active {
                " aria-current=\"page\""
            } else {
                ""
            };
            let base = network_admin_base.trim_end_matches('/');
            let url = format!("{base}/{rel_url}?id={blog_id}");
            screen_links.push(format!(
                "<a href=\"{}\" id=\"{}\" class=\"{classes}\"{aria}>{}</a>",
                esc_html(&url),
                esc_html(&link_id),
                esc_html(&label)
            ));
        }
    }
    format!(
        "<nav class=\"nav-tab-wrapper wp-clearfix\" aria-label=\"Secondary menu\">{}</nav>",
        screen_links.join("")
    )
}

/// `get_site_screen_help_tab_args()` from `wp-admin/includes/ms.php`.
pub fn get_site_screen_help_tab_args(network_themes_url: &str) -> PhpArray {
    let mut out = PhpArray::new();
    out.insert(k("id"), sv("overview"));
    out.insert(k("title"), sv("Overview"));
    let content = format!(
        "<p>The menu is for editing information specific to individual sites, particularly if the admin area of a site is unavailable.</p><p><strong>Info</strong> &mdash; The site URL is rarely edited as this can cause the site to not work properly. The Registered date and Last Updated date are displayed. Network admins can mark a site as archived, spam, deleted and mature, to remove from public listings or disable.</p><p><strong>Users</strong> &mdash; This displays the users associated with this site. You can also change their role, reset their password, or remove them from the site. Removing the user from the site does not remove the user from the network.</p><p><strong>Themes</strong> &mdash; This area shows themes that are not already enabled across the network. Enabling a theme in this menu makes it accessible to this site. It does not activate the theme, but allows it to show in the site&#8217;s Appearance menu. To enable a theme for the entire network, see the <a href=\"{network_themes_url}\">Network Themes</a> screen.</p><p><strong>Settings</strong> &mdash; This page shows a list of all settings associated with this site. Some are created by WordPress and others are created by plugins you activate. Note that some fields are grayed out and say Serialized Data. You cannot modify these values due to the way the setting is stored in the database.</p>"
    );
    out.insert(k("content"), sv(&content));
    out
}

/// `get_site_screen_help_sidebar_content()` from `wp-admin/includes/ms.php`.
pub fn get_site_screen_help_sidebar_content() -> String {
    "<p><strong>For more information:</strong></p><p><a href=\"https://developer.wordpress.org/advanced-administration/multisite/admin/#network-admin-sites-screen\">Documentation on Site Management</a></p><p><a href=\"https://wordpress.org/support/forum/multisite/\">Support forums</a></p>".to_string()
}

/// `wp_ensure_editable_role()` from `wp-admin/includes/ms.php`.
pub fn wp_ensure_editable_role(editable_roles: &[String], role: &str) -> Result<(), String> {
    if editable_roles.iter().any(|r| r == role) {
        Ok(())
    } else {
        Err("Sorry, you are not allowed to give users that role.".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quota_and_helpers_behave_like_wp() {
        let mut cfg = QuotaConfig {
            upload_space_check_disabled: false,
            space_allowed_mb: 10,
            space_used_mb: 12.0,
            fileupload_maxk: 1500,
            wp_importing: false,
        };
        assert!(upload_is_user_over_quota(&cfg, false).0);
        assert_eq!(fix_import_form_size(&cfg, 500_000), 0);
        assert!(wpmu_check_available_space(false, 10, 12.0).is_err());

        cfg.space_used_mb = 2.0;
        assert!(!upload_is_user_over_quota(&cfg, false).0);
        assert_eq!(fix_import_form_size(&cfg, 500_000), 500_000);
        assert!(wpmu_check_available_space(false, 10, 2.0).is_ok());

        let mut file = PhpArray::new();
        file.insert(k("error"), Value::Int(0));
        let checked = check_upload_size(&cfg, file, 2_000_000);
        assert!(str_from_val(checked.get(&k("error")).unwrap()).contains("1500 KB"));

        assert!(wp_ensure_editable_role(&["editor".into()], "editor").is_ok());
        assert!(wp_ensure_editable_role(&["editor".into()], "administrator").is_err());
        assert!(is_wpmu_sitewide_plugin("<?php\n/* Network: true */\n"));
        assert!(!is_wpmu_sitewide_plugin("<?php\n/* Network: false */\n"));
    }
}
