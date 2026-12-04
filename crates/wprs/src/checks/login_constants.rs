//! A freshly installed site whose wprs.toml defines WordPress constants that
//! the installer and the example configurations write: wp-login.php, wp-admin
//! and REST writes, through the same entry point `wprs serve` uses.
//!
//! A constant set to the value WordPress itself gives it when wp-config.php
//! leaves it out (SCRIPT_DEBUG false for a release, EMPTY_TRASH_DAYS 30, ...)
//! changes nothing, so these requests must answer as on a site without it.
//! A value whose behaviour is not ported still answers 501.

use axum::{
    body::Body,
    http::{HeaderMap, Request, StatusCode, header},
    response::IntoResponse,
};
use std::{path::PathBuf, sync::Arc};

const HOST: &str = "example.test";
const URL: &str = "http://example.test";
const PASSWORD: &str = "Login-constants-check-1";

struct Site {
    dir: PathBuf,
    boot: Arc<super::Boot>,
}

impl Drop for Site {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Installs a SQLite site whose `[wordpress]` table ends with `constants`,
/// as `wprs install` does, and boots it as `wprs serve` does.
fn site(name: &str, constants: &str) -> Site {
    let dir = std::env::temp_dir().join(format!(
        "wprs-login-constants-{}-{name}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create the site directory");
    let site_dir = dir.display();
    let mut source = format!(
        "[database]\ndriver = \"sqlite\"\npath = \"{site_dir}/site.sqlite\"\nprefix = \"wp_\"\n\n\
         [mail]\ntransport = \"log\"\nlog_path = \"{site_dir}/mail.log\"\n\n[wordpress]\n"
    );
    for (index, key) in [
        "AUTH_KEY",
        "SECURE_AUTH_KEY",
        "LOGGED_IN_KEY",
        "NONCE_KEY",
        "AUTH_SALT",
        "SECURE_AUTH_SALT",
        "LOGGED_IN_SALT",
        "NONCE_SALT",
    ]
    .into_iter()
    .enumerate()
    {
        source.push_str(&format!("{key} = \"{}\"\n", index.to_string().repeat(64)));
    }
    source.push_str(constants);
    let config_path = dir.join("wprs.toml");
    std::fs::write(&config_path, source).expect("write wprs.toml");
    let config = super::config::Config::read(&config_path).expect("read wprs.toml");
    super::install::install_site(
        &config.database,
        Arc::new(config.mail.clone()),
        &wprs_admin::upgrade::Install {
            title: b"Login constants",
            user_name: b"admin",
            user_email: b"admin@example.test",
            public: true,
            password: PASSWORD.as_bytes(),
            url: URL,
            is_ssl: false,
            force_ssl_admin: false,
            language: b"",
        },
    )
    .expect("install the site");
    let asset_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repository root");
    // `wprs serve --root`: wp-login.php reads wp-content/languages from it.
    let _ = super::login::INSTALL_ROOT.set(asset_root.clone());
    let boot = super::boot(&config_path, &asset_root, 2).expect("boot the site");
    Site { dir, boot }
}

struct Answer {
    status: StatusCode,
    headers: HeaderMap,
    body: String,
}

impl Answer {
    fn location(&self) -> &str {
        self.headers
            .get(header::LOCATION)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
    }
}

/// A browser's cookie jar, reduced to name=value pairs.
#[derive(Default)]
struct Jar(Vec<(String, String)>);

impl Jar {
    fn take(&mut self, headers: &HeaderMap) {
        for value in headers.get_all(header::SET_COOKIE) {
            let Some(pair) = value.to_str().ok().and_then(|v| v.split(';').next()) else {
                continue;
            };
            let Some((name, value)) = pair.split_once('=') else {
                continue;
            };
            self.0.retain(|(n, _)| n != name);
            // An emptied cookie is a deletion.
            if !value.is_empty() && value != "deleted" && value != "+" {
                self.0.push((name.to_string(), value.to_string()));
            }
        }
    }

    fn header(&self) -> String {
        self.0
            .iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect::<Vec<_>>()
            .join("; ")
    }

    fn has(&self, prefix: &str) -> bool {
        self.0.iter().any(|(name, _)| name.starts_with(prefix))
    }
}

async fn send(
    site: &Site,
    method: &str,
    path: &str,
    jar: &Jar,
    extra: &[(&str, &str)],
    body: &str,
) -> Answer {
    let mut request = Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, HOST);
    if !jar.0.is_empty() {
        request = request.header(header::COOKIE, jar.header());
    }
    for (name, value) in extra {
        request = request.header(*name, *value);
    }
    let request = request
        .body(Body::from(body.to_string()))
        .expect("build the request");
    let response = super::entry_point(&site.boot, request)
        .await
        .into_response();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("read the response body");
    Answer {
        status,
        headers,
        body: String::from_utf8_lossy(&bytes).into_owned(),
    }
}

/// application/x-www-form-urlencoded, as a browser sends a form.
fn form(fields: &[(&str, &str)]) -> String {
    fn encode(value: &str) -> String {
        value
            .bytes()
            .map(|byte| match byte {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'*' => {
                    char::from(byte).to_string()
                }
                b' ' => "+".to_string(),
                _ => format!("%{byte:02X}"),
            })
            .collect()
    }
    fields
        .iter()
        .map(|(name, value)| format!("{}={}", encode(name), encode(value)))
        .collect::<Vec<_>>()
        .join("&")
}

/// The login page loads, the administrator logs in, and the dashboard opens.
/// Returns the logged-in cookie jar and the REST nonce the dashboard prints
/// for wp.apiFetch.
async fn logs_in(site: &Site, case: &str) -> (Jar, String) {
    let mut jar = Jar::default();
    let admin = send(site, "GET", "/wp-admin/", &jar, &[], "").await;
    assert_eq!(
        admin.status,
        StatusCode::FOUND,
        "{case}: /wp-admin/ logged out"
    );
    assert!(
        admin.location().contains("/wp-login.php"),
        "{case}: /wp-admin/ sends a visitor to the login page, not {:?}",
        admin.location()
    );
    let page = send(site, "GET", "/wp-login.php", &jar, &[], "").await;
    assert_eq!(
        page.status,
        StatusCode::OK,
        "{case}: GET /wp-login.php: {}",
        page.body
    );
    assert!(
        page.body.contains("id=\"loginform\""),
        "{case}: the login form"
    );
    jar.take(&page.headers);
    let login = send(
        site,
        "POST",
        "/wp-login.php",
        &jar,
        &[(
            header::CONTENT_TYPE.as_str(),
            "application/x-www-form-urlencoded",
        )],
        &form(&[
            ("log", "admin"),
            ("pwd", PASSWORD),
            ("wp-submit", "Log In"),
            ("redirect_to", &format!("{URL}/wp-admin/")),
            ("testcookie", "1"),
        ]),
    )
    .await;
    assert_eq!(
        login.status,
        StatusCode::FOUND,
        "{case}: POST /wp-login.php"
    );
    assert_eq!(
        login.location(),
        format!("{URL}/wp-admin/"),
        "{case}: login"
    );
    jar.take(&login.headers);
    assert!(jar.has("wordpress_logged_in_"), "{case}: logged-in cookie");
    let dashboard = send(site, "GET", "/wp-admin/", &jar, &[], "").await;
    assert_eq!(dashboard.status, StatusCode::OK, "{case}: the dashboard");
    assert!(
        dashboard.body.contains("<h1>Dashboard</h1>"),
        "{case}: the dashboard's heading"
    );
    let marker = "createNonceMiddleware( \"";
    let start = dashboard
        .body
        .find(marker)
        .map(|at| at + marker.len())
        .unwrap_or_else(|| panic!("{case}: the dashboard's REST nonce"));
    let end = dashboard.body[start..].find('"').expect("nonce end") + start;
    let nonce = dashboard.body[start..end].to_string();
    (jar, nonce)
}

/// What the block editor sends to save a new draft.
async fn create_post(site: &Site, jar: &Jar, nonce: &str) -> Answer {
    send(
        site,
        "POST",
        "/?rest_route=/wp/v2/posts",
        jar,
        &[
            (header::CONTENT_TYPE.as_str(), "application/json"),
            ("x-wp-nonce", nonce),
        ],
        r#"{"title":"Saved from the editor","status":"draft"}"#,
    )
    .await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn login_admin_and_rest_writes_with_configured_constants() {
    // SCRIPT_DEBUG absent, and false: WordPress's own value for a release.
    for (case, constants) in [
        ("script_debug_absent", ""),
        ("script_debug_false", "SCRIPT_DEBUG = false\n"),
    ] {
        let site = site(case, constants);
        let (jar, nonce) = logs_in(&site, case).await;
        let created = create_post(&site, &jar, &nonce).await;
        assert_eq!(
            created.status,
            StatusCode::CREATED,
            "{case}: {}",
            created.body
        );
    }

    // SCRIPT_DEBUG true asks for unminified, unconcatenated scripts, which
    // wprs does not serve: the login page and the admin refuse, as before.
    {
        let case = "script_debug_true";
        let site = site(case, "SCRIPT_DEBUG = true\n");
        let jar = Jar::default();
        let page = send(&site, "GET", "/wp-login.php", &jar, &[], "").await;
        assert_eq!(
            page.status,
            StatusCode::NOT_IMPLEMENTED,
            "{case}: wp-login.php"
        );
        let admin = send(&site, "GET", "/wp-admin/", &jar, &[], "").await;
        assert_eq!(
            admin.status,
            StatusCode::NOT_IMPLEMENTED,
            "{case}: wp-admin"
        );
    }

    // What deploy/install.sh used to write, and every other login and write
    // constant set to the value WordPress uses when wp-config.php leaves it
    // out.
    {
        let case = "wordpress_defaults";
        let site = site(
            case,
            "WP_DEBUG = false\nWP_DEBUG_LOG = false\nWP_DEBUG_DISPLAY = false\n\
             SCRIPT_DEBUG = false\nEMPTY_TRASH_DAYS = 30\nWP_POST_REVISIONS = true\n\
             MEDIA_TRASH = false\nCONCATENATE_SCRIPTS = true\nCOMPRESS_SCRIPTS = true\n\
             COMPRESS_CSS = true\nENFORCE_GZIP = false\n",
        );
        let (jar, nonce) = logs_in(&site, case).await;
        let created = create_post(&site, &jar, &nonce).await;
        assert_eq!(
            created.status,
            StatusCode::CREATED,
            "{case}: {}",
            created.body
        );
    }

    // A revision limit needs wp_save_post_revision()'s pruning, not ported:
    // logging in works, saving still answers 501.
    {
        let case = "revision_limit";
        let site = site(case, "WP_POST_REVISIONS = 10\n");
        let (jar, nonce) = logs_in(&site, case).await;
        let created = create_post(&site, &jar, &nonce).await;
        assert_eq!(
            created.status,
            StatusCode::NOT_IMPLEMENTED,
            "{case}: {}",
            created.body
        );
    }
}
