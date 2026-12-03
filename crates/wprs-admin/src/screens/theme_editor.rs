//! wp-admin/theme-editor.php over the theme directory wprs serves from.
//!
//! A wprs theme directory is the Rust-crate equivalent of a WordPress theme
//! (SPEC §8.1): its files are not the PHP theme's, so the file tree differs
//! by construction and the harness sets it aside (NORMALISE.md, "Theme file
//! editor tree"). Everything else is WordPress's screen. Themes are compiled
//! in, so saving a file (which would change nothing until a rebuild) answers
//! 501 (docs/DEVIATIONS.md).
use super::options::Request;
use super::page::{self, esc_attr, esc_html, esc_url, lossy, nonce};
use super::routes::Screen;
use super::{Result, require_unhooked, unsupported};
use crate::Ctx;
use std::path::{Path, PathBuf};
use wprs_feeds::Response;
use wprs_php::{Key, PhpArray, Value};

const NOTICE_TEMPLATE: &str = include_str!("templates/file_editor_notice.html");
const WARNING: &str = include_str!("templates/file_editor_warning.html");
const CODE_EDITOR: &str = include_str!("templates/code_editor.json");

/// wp_get_theme_file_editable_extensions().
const EXTENSIONS: [&str; 33] = [
    "bash", "conf", "css", "diff", "htm", "html", "http", "inc", "include", "js", "mjs", "json",
    "jsx", "less", "md", "patch", "php", "php3", "php4", "php5", "php7", "phps", "phtml", "sass",
    "scss", "sh", "sql", "svg", "text", "txt", "xml", "yaml", "yml",
];

/// WP_Theme::scandir( $path, $extension, -1 ): relative path => full path,
/// in scandir()'s byte order, recursing into directories.
fn scandir(
    path: &Path,
    extension: &str,
    relative: &str,
    out: &mut Vec<(String, PathBuf)>,
) -> Result<()> {
    let mut names: Vec<String> = std::fs::read_dir(path)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok().and_then(|e| e.file_name().into_string().ok()))
        .collect();
    names.sort();
    for name in names {
        if name.starts_with('.')
            || ["CVS", "node_modules", "vendor", "bower_components"].contains(&name.as_str())
        {
            continue;
        }
        let full = path.join(&name);
        if full.is_dir() {
            scandir(&full, extension, &format!("{relative}{name}/"), out)?;
        } else if name.ends_with(&format!(".{extension}")) {
            out.push((format!("{relative}{name}"), full));
        }
    }
    Ok(())
}

/// The theme's editable files as theme-editor.php orders $allowed_files.
fn allowed_files(dir: &Path) -> Result<Vec<(String, PathBuf)>> {
    let mut allowed: Vec<(String, PathBuf)> = Vec::new();
    let add = |files: Vec<(String, PathBuf)>, allowed: &mut Vec<(String, PathBuf)>| {
        for (k, v) in files {
            if !allowed.iter().any(|(a, _)| *a == k) {
                allowed.push((k, v));
            }
        }
    };
    for ext in EXTENSIONS {
        let mut files = Vec::new();
        scandir(dir, ext, "", &mut files)?;
        if ext == "css" {
            // $allowed_files['style.css'] = $style_files['style.css'] first.
            if let Some(style) = files.iter().find(|(k, _)| k == "style.css").cloned() {
                add(vec![style], &mut allowed);
            }
        }
        add(files, &mut allowed);
    }
    for front in ["functions.php", "style.css"] {
        if let Some(i) = allowed.iter().position(|(k, _)| k == front) {
            let item = allowed.remove(i);
            allowed.insert(0, item);
        }
    }
    Ok(allowed)
}

/// sanitize_text_field() for the plain values this screen takes.
fn field(request: &Request, name: &str) -> Result<String> {
    match request.request_value_slashed(name) {
        None => Ok(String::new()),
        Some(Value::String(s)) => {
            let s = super::options::unslash(&s);
            if s.iter()
                .any(|b| b.is_ascii_control() || matches!(b, b'<' | b'>' | b'%'))
            {
                return unsupported("theme-editor.php values needing sanitize_text_field");
            }
            Ok(lossy(s.trim_ascii()))
        }
        Some(_) => unsupported("array theme-editor.php arguments"),
    }
}

/// The file tree (set aside by the harness): one list item per file.
fn tree(
    ctx: &mut Ctx,
    allowed: &[(String, PathBuf)],
    stylesheet: &str,
    current: &str,
) -> Result<String> {
    let mut out = String::new();
    for (relative, _) in allowed {
        let url = crate::login::admin_url(
            ctx,
            &format!(
                "theme-editor.php?file={}&theme={stylesheet}",
                relative.replace('/', "%2F")
            ),
            "admin",
        )?;
        let url = esc_url(ctx, &url)?;
        let class = if relative == current {
            "current-file"
        } else {
            ""
        };
        out.push_str(&format!(
            "<li role=\"none\" class=\"{class}\"><a role=\"treeitem\" href=\"{url}\">{}</a></li>",
            esc_html(ctx, relative.as_bytes())?
        ));
    }
    Ok(out)
}

/// The screens this module serves.
pub(crate) const SCREENS: &[Screen] = &[Screen::get_post("theme-editor.php", |ctx, _, query| {
    serve(ctx, query)
})];

pub(crate) fn serve(ctx: &mut Ctx, query: &str) -> Result<Response> {
    let request = Request::parse(ctx, query)?;
    let mut admin = match super::screens::bootstrap(ctx, "theme-editor.php", "")? {
        Ok(admin) => admin,
        Err(denied) => return Ok(denied),
    };
    if !admin.can(ctx, "edit_themes")? {
        return super::screens::die(
            ctx,
            &admin,
            "<p>Sorry, you are not allowed to edit templates for this site.</p>",
            None,
            500,
        );
    }
    if ctx.method == "POST" {
        return unsupported("saving files of compiled-in themes");
    }
    for hook in [
        "wp_theme_editor_filetypes",
        "theme_scandir_exclusions",
        "wp_code_editor_settings",
        "wp_enqueue_code_editor",
        "wp_admin_notice",
        "wp_admin_notice_args",
        "wp_admin_notice_markup",
        "editable_extensions",
    ] {
        require_unhooked(ctx, hook)?;
    }
    admin.title = "Edit Themes".into();
    admin.parent_file = "themes.php".into();
    admin.screen.add_help(("overview".into(), "Overview".into(), "<p>You can use the theme file editor to edit the individual CSS and PHP files which make up your theme.</p><p>Begin by choosing a theme to edit from the dropdown menu and clicking the Select button. A list then appears of the theme&#8217;s template files. Clicking once on any file name causes the file to appear in the large Editor box.</p><p>For PHP files, you can use the documentation dropdown to select from functions recognized in that file. Look Up takes you to a web page with reference material about that particular function.</p><p id=\"editor-keyboard-trap-help-1\">When using a keyboard to navigate:</p><ul><li id=\"editor-keyboard-trap-help-2\">In the editing area, the Tab key enters a tab character.</li><li id=\"editor-keyboard-trap-help-3\">To move away from this area, press the Esc key followed by the Tab key.</li><li id=\"editor-keyboard-trap-help-4\">Screen reader users: when in forms mode, you may need to press the Esc key twice.</li></ul><p>After typing in your edits, click Update File.</p><p><strong>Advice:</strong> Think very carefully about your site crashing if you are live-editing the theme currently in use.</p><p>Upgrading to a newer version of the same theme will override changes made here. To avoid this, consider creating a <a href=\"https://developer.wordpress.org/themes/advanced-topics/child-themes/\">child theme</a> instead.</p>".into()));
    admin.screen.set_help_sidebar("<p><strong>For more information:</strong></p><p><a href=\"https://developer.wordpress.org/themes/\">Documentation on Theme Development</a></p><p><a href=\"https://wordpress.org/documentation/article/appearance-theme-file-editor-screen/\">Documentation on Editing Themes</a></p><p><a href=\"https://developer.wordpress.org/advanced-administration/wordpress/edit-files/\">Documentation on Editing Files</a></p><p><a href=\"https://developer.wordpress.org/themes/basics/template-tags/\">Documentation on Template Tags</a></p><p><a href=\"https://wordpress.org/support/forums/\">Support forums</a></p>".into());
    let _action = field(&request, "action")?;
    let theme_arg = field(&request, "theme")?;
    let file_arg = field(&request, "file")?;
    let error_arg = request.request_value("error").is_some_and(|v| v.to_bool());
    let active = lossy(&page::option_bytes(ctx, "stylesheet")?);
    let stylesheet = if theme_arg.is_empty() {
        active.clone()
    } else {
        theme_arg
    };
    let themes = super::themes::installed(ctx)?;
    let Some(theme) = themes.iter().find(|t| t.stylesheet == stylesheet) else {
        return super::screens::die(
            ctx,
            &admin,
            "The requested theme does not exist.",
            None,
            500,
        );
    };
    let Some(bundled) = theme.bundled else {
        return unsupported("the theme file editor for classic themes");
    };
    let _ = bundled;
    let root = crate::login::INSTALL_ROOT
        .get()
        .cloned()
        .ok_or("no install root")?;
    let dir = super::theme_dir(&root, &stylesheet);
    let allowed = allowed_files(&dir)?;
    let (relative, file) = if file_arg.is_empty() {
        let Some((_, path)) = allowed.iter().find(|(k, _)| k == "style.css") else {
            return unsupported("themes without style.css");
        };
        ("style.css".to_string(), path.clone())
    } else {
        (file_arg.clone(), dir.join(&file_arg))
    };
    // validate_file_to_edit(): no traversal, and one of the allowed files.
    if relative.contains("..") || !allowed.iter().any(|(_, p)| *p == file) {
        return super::screens::die(ctx, &admin, "Sorry, that file cannot be edited.", None, 500);
    }
    // wp_enqueue_code_editor( compact( 'file' ) ): the pinned settings for
    // the file's type.
    if matches!(page::user_option(ctx, admin.user_id, "syntax_highlighting")?, Value::String(ref s) if s == b"false")
    {
        return unsupported("the theme file editor without syntax highlighting");
    }
    let ext = relative
        .rsplit('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let data: serde_json::Value = serde_json::from_str(CODE_EDITOR).map_err(|e| e.to_string())?;
    let Some(editor) = data["types"].get(&ext) else {
        return unsupported("code editor settings for this file type");
    };
    for handle in editor["scripts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|h| h.as_str())
    {
        admin.enqueue_script(handle)?;
    }
    for handle in editor["styles"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|h| h.as_str())
    {
        admin.enqueue_style(handle)?;
    }
    if let Some(after) = editor["after"].as_object() {
        for (handle, scripts) in after {
            for script in scripts
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|s| s.as_str())
            {
                admin.scripts.add_inline_script(handle, script, true);
            }
        }
    }
    let settings = editor["settings"]
        .as_str()
        .ok_or("pinned code editor settings")?
        .to_string();
    admin.enqueue_script("wp-theme-plugin-editor")?;
    admin.scripts.add_inline_script(
        "wp-theme-plugin-editor",
        &format!("jQuery( function( $ ) {{ wp.themePluginEditor.init( $( \"#template\" ), {settings} ); }} )"),
        true,
    );
    admin.scripts.add_inline_script(
        "wp-theme-plugin-editor",
        "wp.themePluginEditor.themeOrPlugin = \"theme\";",
        true,
    );
    let menu_html = super::menu::output(ctx, &mut admin)?;
    let mut body = page::header(ctx, &mut admin, &menu_html)?;
    // update_recently_edited( $file ). Record the logical WordPress path
    // under INSTALL_ROOT so deployed sites and source-checkout harness runs
    // both match `<ABSPATH>/wp-content/themes/<stylesheet>/<relative>`.
    let logical_file = root
        .join("wp-content")
        .join("themes")
        .join(&stylesheet)
        .join(&relative);
    let path = logical_file
        .to_str()
        .ok_or("non-UTF-8 theme path")?
        .to_string();
    let mut recent: Vec<Value> = match page::option(ctx, "recently_edited")? {
        Value::Array(a) => a.iter().map(|(_, v)| v.clone()).collect(),
        // (array) false is array( false ).
        other => vec![other],
    };
    let path_value = Value::String(path.as_bytes().to_vec());
    if recent.is_empty() {
        recent = vec![path_value];
    } else {
        // array_reverse, append, array_reverse, array_unique (string forms).
        recent.insert(0, path_value);
        let text = |v: &Value| -> Vec<u8> {
            match v {
                Value::String(s) => s.clone(),
                Value::Bool(true) => b"1".to_vec(),
                Value::Int(n) => n.to_string().into_bytes(),
                _ => Vec::new(),
            }
        };
        let mut seen: Vec<Vec<u8>> = Vec::new();
        recent.retain(|v| {
            let t = text(v);
            let fresh = !seen.contains(&t);
            if fresh {
                seen.push(t);
            }
            fresh
        });
        if recent.len() > 5 {
            recent.pop();
        }
    }
    let mut stored = PhpArray::new();
    for (i, v) in recent.into_iter().enumerate() {
        stored.insert(Key::Int(i as i64), v);
    }
    wprs_options::update(ctx, "recently_edited", Value::Array(stored), &Value::Null)
        .map_err(|e| e.to_string())?;
    let error = error_arg || !file.is_file();
    let content = if error {
        String::new()
    } else {
        let bytes = std::fs::read(&file).map_err(|e| e.to_string())?;
        if ext == "php" || ext.starts_with("php") || ext == "phtml" || ext == "inc" {
            return unsupported("PHP files in the theme file editor");
        }
        lossy(&super::edit::esc_textarea(&bytes)?)
    };
    let name = super::themes::file_header(theme, "Name");
    let mut out = String::from("<div class=\"wrap\">\n<h1>Edit Themes</h1>\n\n");
    if request.get.get(&Key::from_bytes(b"a".to_vec())).is_some() {
        out.push_str("<div id=\"message\" class=\"notice is-dismissible updated\"><p>File edited successfully.</p></div>");
    }
    if relative.ends_with(".css") {
        if admin.can(ctx, "edit_theme_options")? {
            let url = crate::login::admin_url(
                ctx,
                "site-editor.php?p=%2Fstyles&section=%2Fcss",
                "admin",
            )?;
            let url = esc_url(ctx, &url)?;
            out.push_str(&format!("<div id=\"message\" class=\"notice notice-info\"><p><p><strong>Did you know?</strong></p><p>There is no need to change your CSS here &mdash; you can edit and live preview CSS changes in the <a href=\"{url}\">built-in CSS editor</a>.</p></p></div>"));
        }
        let physical_path = file.to_string_lossy();
        let min = PathBuf::from(format!(
            "{}.min.css",
            physical_path.trim_end_matches(".css")
        ));
        if min.exists() {
            out.push_str("<div id=\"wp-css-min-warning\" class=\"notice notice-warning\"><p><p><strong>There is a minified version of this stylesheet.</strong></p><p>It is likely that this unminified stylesheet will not be served to visitors.</p></p></div>");
        }
    }
    let status = if stylesheet == active {
        "active"
    } else {
        "inactive"
    };
    let file_show = esc_html(ctx, relative.as_bytes())?;
    out.push_str(&format!("\n<div class=\"fileedit-sub\">\n<div class=\"alignleft\">\n<h2>\n\tEditing <strong>{name}</strong> ({status})</h2>\n <span><strong>File: {file_show}</strong></span></div>\n<div class=\"alignright\">\n\t<form action=\"theme-editor.php\" method=\"get\">\n\t\t<label for=\"theme\" id=\"theme-plugin-editor-selector\">Select theme to edit: </label>\n\t\t<select name=\"theme\" id=\"theme\">\n\t\t"));
    let mut sorted: Vec<(String, String)> = themes
        .iter()
        .map(|t| {
            (
                super::themes::file_header(t, "Name"),
                t.stylesheet.to_string(),
            )
        })
        .collect();
    sorted.sort_by_key(|(n, _)| n.to_lowercase());
    for (theme_name, slug) in sorted {
        let selected = if slug == stylesheet {
            " selected=\"selected\""
        } else {
            ""
        };
        out.push_str(&format!(
            "\n\t<option value=\"{}\"{selected}>{theme_name}</option>",
            esc_attr(ctx, slug.as_bytes())?
        ));
    }
    out.push_str("\t\t</select>\n\t\t<input type=\"submit\" name=\"Submit\" id=\"Submit\" class=\"button\" value=\"Select\"  />\t</form>\n</div>\n<br class=\"clear\" />\n</div>\n\n\n<div id=\"templateside\">\n\t<h2 id=\"theme-files-label\">Theme Files</h2>\n\t<ul role=\"tree\" aria-labelledby=\"theme-files-label\">\n\t\t\t\t<li role=\"treeitem\" tabindex=\"-1\" aria-expanded=\"true\" aria-level=\"1\" aria-posinset=\"1\" aria-setsize=\"1\">\n\t\t\t<ul role=\"group\">\n");
    out.push_str(&tree(ctx, &allowed, &stylesheet, &relative)?);
    out.push_str("\t\t\t</ul>\n\t\t</li>\n\t</ul>\n</div>\n\n");
    if error {
        out.push_str("<div class=\"notice error\"><p>File does not exist! Please double check the name and try again.</p></div>");
    } else {
        let token = nonce(ctx, &format!("edit-theme_{stylesheet}_{relative}"))?;
        let referer = {
            let uri = ctx.request_uri.clone();
            let uri = if uri.contains(&b'?') {
                wprs_formatting::query_arg::add_query_arg(
                    ctx,
                    &[(b"_wp_http_referer".to_vec(), Value::Bool(false))],
                    &uri,
                )
                .map_err(|e| e.to_string())?
            } else {
                uri
            };
            esc_url(ctx, &uri)?
        };
        let relative_attr = esc_attr(ctx, relative.as_bytes())?;
        let theme_attr = esc_attr(ctx, stylesheet.as_bytes())?;
        out.push_str(&format!("\t<form name=\"template\" id=\"template\" action=\"theme-editor.php\" method=\"post\">\n\t\t<input type=\"hidden\" id=\"nonce\" name=\"nonce\" value=\"{token}\" /><input type=\"hidden\" name=\"_wp_http_referer\" value=\"{referer}\" />\t\t<div>\n\t\t\t<label for=\"newcontent\" id=\"theme-plugin-editor-label\">Selected file content:</label>\n\t\t\t<textarea cols=\"70\" rows=\"30\" name=\"newcontent\" id=\"newcontent\" aria-describedby=\"editor-keyboard-trap-help-1 editor-keyboard-trap-help-2 editor-keyboard-trap-help-3 editor-keyboard-trap-help-4\">{content}</textarea>\n\t\t\t<input type=\"hidden\" name=\"action\" value=\"update\" />\n\t\t\t<input type=\"hidden\" name=\"file\" value=\"{relative_attr}\" />\n\t\t\t<input type=\"hidden\" name=\"theme\" value=\"{theme_attr}\" />\n\t\t</div>\n\n\t\t\n\t\t<div>\n\t\t\t<div class=\"editor-notices\">\n\t\t\t\t\t\t\t</div>\n\t\t\t"));
        let writable = std::fs::metadata(&file).is_ok_and(|m| !m.permissions().readonly());
        if writable {
            out.push_str("\t\t\t\t<p class=\"submit\">\n\t\t\t\t\t<input type=\"submit\" name=\"submit\" id=\"submit\" class=\"button button-primary\" value=\"Update File\"  />\t\t\t\t\t<span class=\"spinner\"></span>\n\t\t\t\t</p>\n\t\t\t\t\t\t</div>\n\n");
        } else {
            out.push_str("\t\t\t\t<p>\n\t\t\t\t\tYou need to make this file writable before you can save your changes. See <a href=\"https://developer.wordpress.org/advanced-administration/server/file-permissions/\">Changing File Permissions</a> for more information.\t\t\t\t</p>\n\t\t\t\t\t\t</div>\n\n");
        }
        out.push_str(NOTICE_TEMPLATE);
        out.push_str("\n\t\t</form>\n\t");
    }
    out.push_str("<br class=\"clear\" />\n</div>\n");
    // The "Heads up!" dialog unless the user dismissed theme_editor_notice.
    let dismissed = match page::user_option(ctx, admin.user_id, "dismissed_wp_pointers")? {
        Value::String(s) => lossy(&s),
        _ => String::new(),
    };
    if !dismissed.split(',').any(|p| p == "theme_editor_notice") {
        // "Go back" returns to the referer, unless that is the editor or the
        // login screen: parse_url( $referer, PHP_URL_PATH ) then basename().
        let mut return_url = lossy(&crate::login::admin_url(ctx, "/", "admin")?);
        if let Some(referer) = super::terms::wp_get_referer(ctx, &request)? {
            let path = referer
                .iter()
                .position(|b| *b == b'?' || *b == b'#')
                .map_or(&referer[..], |end| &referer[..end]);
            let path = match path.windows(3).position(|w| w == b"://") {
                Some(at) => path[at + 3..]
                    .iter()
                    .position(|b| *b == b'/')
                    .map_or(&b""[..], |slash| &path[at + 3 + slash..]),
                None => path,
            };
            let basename = path.rsplit(|b| *b == b'/').next().unwrap_or(b"");
            if basename != b"theme-editor.php" && basename != b"wp-login.php" {
                return_url = lossy(&referer);
            }
        }
        let return_url = esc_url(ctx, return_url.as_bytes())?;
        out.push_str(&WARNING.replace("{{admin}}", &return_url));
    }
    body.extend(out.into_bytes());
    body.extend(page::footer(ctx, &mut admin)?);
    let headers = page::response_headers(ctx, &admin)?;
    Ok(Response {
        status: 200,
        headers,
        body,
    })
}
