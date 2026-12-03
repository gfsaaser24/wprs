//! `wp-includes/ms-load.php` + `wp-includes/ms-settings.php`:
//! Multisite network and site resolution (`ms_load_current_site_and_network`,
//! `get_site_by_path`, `get_network_by_path`, subdirectory prefix stripping).

use crate::{QueryContext, QueryError, wp_network::WpNetwork, wp_site::WpSite};
use wprs_db::esc_sql;
use wprs_php::{Key, PhpArray, Value};

/// Boot-time multisite constants from `wprs.toml` (`ms-settings.php`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MsBootstrapConfig {
    pub subdomain_install: bool,
    pub domain_current_site: Option<String>,
    pub path_current_site: String,
    pub site_id_current_site: i64,
    pub blog_id_current_site: i64,
}

impl Default for MsBootstrapConfig {
    fn default() -> Self {
        Self {
            subdomain_install: false,
            domain_current_site: None,
            path_current_site: "/".to_string(),
            site_id_current_site: 1,
            blog_id_current_site: 1,
        }
    }
}

/// Site availability flags from `wp_blogs` (`ms_site_check()`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SiteStatus {
    Active,
    Deleted,
    Archived,
    Spam,
    NotFound,
}

/// Result of `ms_load_current_site_and_network`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedSite {
    pub network_id: i64,
    pub blog_id: i64,
    pub network_domain: String,
    pub network_path: String,
    pub site_domain: String,
    pub site_path: String,
    /// Leading path prefix to strip before single-site route dispatch on
    /// subdirectory installs (e.g. `"/site2"` for blog path `"/site2/"`, or `""`
    /// for the root site `"/"` and subdomain installs).
    pub strip_path_prefix: String,
    pub status: SiteStatus,
}

impl ResolvedSite {
    /// Strip the resolved sub-site path prefix from a request path (e.g.
    /// `"/site2/wp-admin/edit.php"` -> `"/wp-admin/edit.php"`, `"/site2"` -> `"/"`).
    pub fn strip_from_path<'a>(&self, path: &'a str) -> std::borrow::Cow<'a, str> {
        if self.strip_path_prefix.is_empty() {
            return std::borrow::Cow::Borrowed(path);
        }
        if path == self.strip_path_prefix {
            return std::borrow::Cow::Borrowed("/");
        }
        if let Some(rest) = path.strip_prefix(&self.strip_path_prefix)
            && rest.starts_with('/')
        {
            return std::borrow::Cow::Borrowed(rest);
        }
        std::borrow::Cow::Borrowed(path)
    }
}

fn col_str(row: &crate::Row, name: &str) -> String {
    row.iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .and_then(|(_, v)| v.as_deref())
        .map(|b| String::from_utf8_lossy(b).into_owned())
        .unwrap_or_default()
}

fn col_i64(row: &crate::Row, name: &str) -> i64 {
    col_str(row, name).trim().parse::<i64>().unwrap_or(0)
}

/// Normalize an incoming `HTTP_HOST` header into candidate domains to match
/// against `wp_blogs.domain` and `wp_site.domain`.
/// Preserves explicit non-standard ports (e.g. `127.0.0.1:8101`), also adds
/// the host-without-port and `www.`-stripped variants so both local test ports
/// and standard domains resolve cleanly.
pub fn domain_candidates(raw_host: &str) -> Vec<String> {
    let host = raw_host.trim().to_ascii_lowercase();
    let host = host.trim_end_matches('.');
    if host.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut push = |s: String| {
        if !s.is_empty() && !out.contains(&s) {
            out.push(s);
        }
    };
    // Strip :80 / :443 first (matching ms-settings.php).
    let stripped_std = host
        .strip_suffix(":80")
        .or_else(|| host.strip_suffix(":443"))
        .unwrap_or(host);
    push(stripped_std.to_string());
    if let Some(no_www) = stripped_std.strip_prefix("www.") {
        push(no_www.to_string());
    }
    // Also check host without non-standard port (e.g. 127.0.0.1:8101 -> 127.0.0.1).
    if let Some((h, _port)) = stripped_std.rsplit_once(':')
        && !h.is_empty()
        && !h.contains(':')
    {
        push(h.to_string());
        if let Some(no_www) = h.strip_prefix("www.") {
            push(no_www.to_string());
        }
    }
    out
}

/// Build candidate blog paths from longest prefix down to `"/"`, matching
/// `wp-includes/ms-load.php::get_site_by_path()`.
pub fn path_candidates(
    request_path: &str,
    subdomain_install: bool,
    max_segments: usize,
) -> Vec<String> {
    if subdomain_install {
        return vec!["/".to_string()];
    }
    let trimmed = request_path.split('?').next().unwrap_or(request_path);
    let mut segs: Vec<&str> = trimmed
        .trim_matches('/')
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();
    if segs.len() > max_segments {
        segs.truncate(max_segments);
    }
    let mut paths = Vec::new();
    while !segs.is_empty() {
        paths.push(format!("/{}/", segs.join("/")));
        segs.pop();
    }
    paths.push("/".to_string());
    paths
}

fn sql_in_strings(items: &[String]) -> String {
    items
        .iter()
        .map(|s| {
            let esc = String::from_utf8_lossy(&esc_sql(s.as_bytes())).into_owned();
            format!("'{esc}'")
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Compute the prefix to strip from request URLs for a subdirectory blog.
/// For `site_path = "/site2/"` and `network_path = "/"` -> `"/site2"`.
/// For `site_path = "/"` -> `""`.
pub fn compute_strip_prefix(
    site_path: &str,
    network_path: &str,
    subdomain_install: bool,
) -> String {
    if subdomain_install {
        return String::new();
    }
    let sp = site_path.trim_end_matches('/');
    let np = network_path.trim_end_matches('/');
    if sp.is_empty() || sp == np {
        return String::new();
    }
    sp.to_string()
}

fn row_to_status(row: &crate::Row) -> SiteStatus {
    if col_i64(row, "deleted") != 0 {
        SiteStatus::Deleted
    } else if col_i64(row, "archived") != 0 {
        SiteStatus::Archived
    } else if col_i64(row, "spam") != 0 {
        SiteStatus::Spam
    } else {
        SiteStatus::Active
    }
}

/// `wp-includes/ms-load.php::get_site_by_path()`.
/// Queries `{base_prefix}blogs` for the best matching `(domain, path)` row.
pub fn get_site_by_path<C: QueryContext>(
    ctx: &mut C,
    domain: &str,
    path: &str,
    subdomain_install: bool,
) -> Result<Option<crate::Row>, QueryError> {
    let domains = domain_candidates(domain);
    if domains.is_empty() {
        return Ok(None);
    }
    let paths = path_candidates(path, subdomain_install, 2);
    let base = ctx.base_prefix();
    let sql = format!(
        "SELECT * FROM `{base}blogs` \
         WHERE domain IN ({}) AND path IN ({}) \
         ORDER BY CHAR_LENGTH(domain) DESC, CHAR_LENGTH(path) DESC LIMIT 1",
        sql_in_strings(&domains),
        sql_in_strings(&paths),
    );
    let rows = ctx.query_rows(&sql)?;
    Ok(rows.into_iter().next())
}

/// `wp-includes/ms-load.php::ms_load_current_site_and_network()` +
/// `wp-includes/ms-settings.php` resolution.
pub fn ms_load_current_site_and_network<C: QueryContext>(
    ctx: &mut C,
    cfg: &MsBootstrapConfig,
    request_host: &str,
    request_path: &str,
) -> Result<ResolvedSite, QueryError> {
    let base = ctx.base_prefix();
    let host_domains = domain_candidates(request_host);

    // 1. Resolve current network from `{base_prefix}site`.
    let network_row = if let Some(ref configured_domain) = cfg.domain_current_site {
        let mut net_domains = domain_candidates(configured_domain);
        for d in &host_domains {
            if !net_domains.contains(d) {
                net_domains.push(d.clone());
            }
        }
        let rows = ctx.query_rows(&format!(
            "SELECT * FROM `{base}site` WHERE id = {} LIMIT 1",
            cfg.site_id_current_site.max(1)
        ))?;
        if let Some(row) = rows.into_iter().next() {
            Some(row)
        } else if !net_domains.is_empty() {
            ctx.query_rows(&format!(
                "SELECT * FROM `{base}site` WHERE domain IN ({}) ORDER BY CHAR_LENGTH(domain) DESC, CHAR_LENGTH(path) DESC LIMIT 1",
                sql_in_strings(&net_domains)
            ))?
            .into_iter()
            .next()
        } else {
            None
        }
    } else if !host_domains.is_empty() {
        // Also try parent domains for subdomain installs (e.g. sub.example.test -> example.test).
        let mut search_domains = host_domains.clone();
        for d in &host_domains {
            if let Some((_, parent)) = d.split_once('.')
                && !parent.is_empty()
                && !search_domains.contains(&parent.to_string())
            {
                search_domains.push(parent.to_string());
            }
        }
        let rows = ctx.query_rows(&format!(
            "SELECT * FROM `{base}site` WHERE domain IN ({}) ORDER BY CHAR_LENGTH(domain) DESC, CHAR_LENGTH(path) DESC LIMIT 1",
            sql_in_strings(&search_domains)
        ))?;
        if let Some(row) = rows.into_iter().next() {
            Some(row)
        } else {
            ctx.query_rows(&format!(
                "SELECT * FROM `{base}site` ORDER BY id ASC LIMIT 1"
            ))?
            .into_iter()
            .next()
        }
    } else {
        ctx.query_rows(&format!(
            "SELECT * FROM `{base}site` ORDER BY id ASC LIMIT 1"
        ))?
        .into_iter()
        .next()
    };

    let (network_id, network_domain, network_path) = match network_row {
        Some(ref row) => (col_i64(row, "id").max(1), col_str(row, "domain"), {
            let p = col_str(row, "path");
            if p.is_empty() { "/".to_string() } else { p }
        }),
        None => (
            cfg.site_id_current_site.max(1),
            cfg.domain_current_site
                .clone()
                .or_else(|| host_domains.first().cloned())
                .unwrap_or_default(),
            cfg.path_current_site.clone(),
        ),
    };

    // 2. Resolve current blog from `{base_prefix}blogs`.
    let lookup_host = if request_host.trim().is_empty() {
        network_domain.as_str()
    } else {
        request_host
    };
    let site_row = match get_site_by_path(ctx, lookup_host, request_path, cfg.subdomain_install)? {
        Some(row) => Some(row),
        None if !cfg.subdomain_install => {
            // Subdirectory install requested via a different Host (e.g. loopback port):
            // fall back to matching path against the network's domain or any domain.
            let paths = path_candidates(request_path, false, 2);
            let rows = ctx.query_rows(&format!(
                "SELECT * FROM `{base}blogs` WHERE site_id = {network_id} AND path IN ({}) \
                 ORDER BY CHAR_LENGTH(path) DESC, blog_id ASC LIMIT 1",
                sql_in_strings(&paths)
            ))?;
            rows.into_iter().next()
        }
        None => None,
    };

    // If still not found on subdirectory install, fall back to BLOG_ID_CURRENT_SITE.
    let site_row = match site_row {
        Some(row) => Some(row),
        None if !cfg.subdomain_install => ctx
            .query_rows(&format!(
                "SELECT * FROM `{base}blogs` WHERE blog_id = {} LIMIT 1",
                cfg.blog_id_current_site.max(1)
            ))?
            .into_iter()
            .next(),
        None => None,
    };

    let Some(row) = site_row else {
        return Ok(ResolvedSite {
            network_id,
            blog_id: cfg.blog_id_current_site.max(1),
            network_domain: network_domain.clone(),
            network_path: network_path.clone(),
            site_domain: network_domain,
            site_path: network_path,
            strip_path_prefix: String::new(),
            status: SiteStatus::NotFound,
        });
    };

    let blog_id = col_i64(&row, "blog_id").max(1);
    let resolved_net_id = {
        let sid = col_i64(&row, "site_id");
        if sid > 0 { sid } else { network_id }
    };
    let site_domain = col_str(&row, "domain");
    let site_path = {
        let p = col_str(&row, "path");
        if p.is_empty() { "/".to_string() } else { p }
    };
    let status = row_to_status(&row);
    let strip_path_prefix = compute_strip_prefix(&site_path, &network_path, cfg.subdomain_install);

    // Prime WP_Site and WP_Network objects in the object cache so subsequent
    // get_site() / get_network() calls hit cache.
    let mut site_arr = PhpArray::new();
    for (col, val) in &row {
        site_arr.insert(
            Key::from_bytes(col.as_bytes().to_vec()),
            match val {
                Some(b) => Value::String(b.clone()),
                None => Value::Null,
            },
        );
    }
    let _ = WpSite::new(&site_arr);
    let _ = ctx
        .cache()
        .set(&Value::Int(blog_id), Value::Array(site_arr), b"sites", 0);
    if let Some(net_row) = network_row {
        let mut net_arr = PhpArray::new();
        for (col, val) in &net_row {
            net_arr.insert(
                Key::from_bytes(col.as_bytes().to_vec()),
                match val {
                    Some(b) => Value::String(b.clone()),
                    None => Value::Null,
                },
            );
        }
        let _ = WpNetwork::new(ctx, &net_arr);
        let _ = ctx.cache().set(
            &Value::Int(resolved_net_id),
            Value::Array(net_arr),
            b"networks",
            0,
        );
    }

    Ok(ResolvedSite {
        network_id: resolved_net_id,
        blog_id,
        network_domain,
        network_path,
        site_domain,
        site_path,
        strip_path_prefix,
        status,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use wprs_cache::ObjectCache;
    use wprs_hooks::{HookContext, Hooks};
    use wprs_options::{Flags, OptionError, OptionsContext, OptionsWriteContext, Rows};

    struct MockMsCtx {
        hooks: Hooks<Self>,
        cache: ObjectCache,
        utf8: Option<bool>,
        protocols: wprs_formatting::protocols::ProtocolState,
        kses: wprs_formatting::kses::KsesState<OptionError>,
        entities: wprs_formatting::entities::EntityTables,
        sites: Vec<crate::Row>,
        networks: Vec<crate::Row>,
    }

    impl MockMsCtx {
        fn new(networks: Vec<crate::Row>, sites: Vec<crate::Row>) -> Self {
            Self {
                hooks: Hooks::default(),
                cache: ObjectCache::new(true, 1),
                utf8: Some(true),
                protocols: Default::default(),
                kses: Default::default(),
                entities: Default::default(),
                sites,
                networks,
            }
        }
    }

    fn site_row(id: i64, net_id: i64, domain: &str, path: &str) -> crate::Row {
        vec![
            ("blog_id".into(), Some(id.to_string().into_bytes())),
            ("site_id".into(), Some(net_id.to_string().into_bytes())),
            ("domain".into(), Some(domain.as_bytes().to_vec())),
            ("path".into(), Some(path.as_bytes().to_vec())),
            ("public".into(), Some(b"1".to_vec())),
            ("archived".into(), Some(b"0".to_vec())),
            ("mature".into(), Some(b"0".to_vec())),
            ("spam".into(), Some(b"0".to_vec())),
            ("deleted".into(), Some(b"0".to_vec())),
        ]
    }

    fn net_row(id: i64, domain: &str, path: &str) -> crate::Row {
        vec![
            ("id".into(), Some(id.to_string().into_bytes())),
            ("domain".into(), Some(domain.as_bytes().to_vec())),
            ("path".into(), Some(path.as_bytes().to_vec())),
        ]
    }

    impl HookContext for MockMsCtx {
        fn hooks(&mut self) -> &mut Hooks<Self> {
            &mut self.hooks
        }
    }
    impl wprs_formatting::protocols::ProtocolContext for MockMsCtx {
        fn protocol_state(&mut self) -> &mut wprs_formatting::protocols::ProtocolState {
            &mut self.protocols
        }
    }
    impl wprs_formatting::url::UrlContext for MockMsCtx {
        fn url_entity_tables(&self) -> &wprs_formatting::entities::EntityTables {
            &self.entities
        }
    }
    impl wprs_formatting::escaping::EscapeContext for MockMsCtx {
        fn entity_tables(&self) -> &wprs_formatting::entities::EntityTables {
            &self.entities
        }
    }
    impl wprs_formatting::utf8::Utf8Context for MockMsCtx {
        type Error = OptionError;
        fn cached_utf8_charset(&mut self) -> &mut Option<bool> {
            &mut self.utf8
        }
        fn blog_charset(&mut self) -> Result<Value, Self::Error> {
            Ok(Value::String(b"UTF-8".to_vec()))
        }
    }
    impl wprs_formatting::kses::KsesContext for MockMsCtx {
        fn kses_state(&mut self) -> &mut wprs_formatting::kses::KsesState<Self::Error> {
            &mut self.kses
        }
    }
    impl wprs_formatting::OptionSanitizeContext for MockMsCtx {}
    impl OptionsContext for MockMsCtx {
        fn cache(&mut self) -> &mut ObjectCache {
            &mut self.cache
        }
        fn option_flags(&self) -> Flags {
            Flags {
                multisite: true,
                ..Default::default()
            }
        }
        fn option_rows(&mut self, _: Option<&[Vec<u8>]>) -> Result<Rows, OptionError> {
            Ok(Vec::new())
        }
        fn option_rows_named(&mut self, _: &[Vec<u8>]) -> Result<Rows, OptionError> {
            Ok(Vec::new())
        }
        fn option_value(&mut self, _: &[u8]) -> Result<Option<Vec<u8>>, OptionError> {
            Ok(None)
        }
        fn network_option_value(
            &mut self,
            _: i64,
            _: &[u8],
        ) -> Result<Option<Vec<u8>>, OptionError> {
            Ok(None)
        }
        fn network_option_rows_named(
            &mut self,
            _: i64,
            _: &[Vec<u8>],
        ) -> Result<Rows, OptionError> {
            Ok(Vec::new())
        }
    }
    impl OptionsWriteContext for MockMsCtx {
        fn autoload_candidates(
            &mut self,
            _: &[Vec<u8>],
            _: &[Vec<u8>],
        ) -> Result<Vec<Vec<u8>>, OptionError> {
            Ok(Vec::new())
        }
        fn set_autoload_rows(&mut self, _: &[Vec<u8>], _: &[u8]) -> Result<bool, OptionError> {
            Ok(false)
        }
        fn update_option_row(
            &mut self,
            _: &[u8],
            _: &[u8],
            _: Option<&[u8]>,
        ) -> Result<bool, OptionError> {
            Ok(false)
        }
        fn insert_option_row(&mut self, _: &[u8], _: &[u8], _: &[u8]) -> Result<bool, OptionError> {
            Ok(false)
        }
        fn option_autoload(&mut self, _: &[u8]) -> Result<Option<Vec<u8>>, OptionError> {
            Ok(None)
        }
        fn delete_option_row(&mut self, _: &[u8]) -> Result<bool, OptionError> {
            Ok(false)
        }
    }
    impl QueryContext for MockMsCtx {
        fn query_column(&mut self, _: &str) -> Result<Vec<Vec<u8>>, QueryError> {
            Ok(Vec::new())
        }
        fn query_rows(&mut self, sql: &str) -> Result<Vec<crate::Row>, QueryError> {
            if sql.contains("`wp_site`") {
                return Ok(self.networks.clone());
            }
            if sql.contains("`wp_blogs`") {
                let mut matches: Vec<crate::Row> = self
                    .sites
                    .iter()
                    .filter(|r| {
                        let d = col_str(r, "domain");
                        let p = col_str(r, "path");
                        let id = col_i64(r, "blog_id");
                        if sql.contains("WHERE blog_id = ") {
                            sql.contains(&format!("WHERE blog_id = {id}"))
                        } else if sql.contains("domain IN (") {
                            sql.contains(&format!("'{d}'")) && sql.contains(&format!("'{p}'"))
                        } else {
                            sql.contains(&format!("'{p}'"))
                        }
                    })
                    .cloned()
                    .collect();
                matches.sort_by(|a, b| {
                    col_str(b, "domain")
                        .len()
                        .cmp(&col_str(a, "domain").len())
                        .then_with(|| col_str(b, "path").len().cmp(&col_str(a, "path").len()))
                });
                matches.truncate(1);
                return Ok(matches);
            }
            Ok(Vec::new())
        }
        fn table_prefix(&self) -> String {
            "wp_".into()
        }
    }

    #[test]
    fn resolves_subdirectory_main_and_subsite() {
        let mut ctx = MockMsCtx::new(
            vec![net_row(1, "example.test", "/")],
            vec![
                site_row(1, 1, "example.test", "/"),
                site_row(2, 1, "example.test", "/site2/"),
            ],
        );
        let cfg = MsBootstrapConfig {
            subdomain_install: false,
            domain_current_site: Some("example.test".into()),
            ..Default::default()
        };

        let main =
            ms_load_current_site_and_network(&mut ctx, &cfg, "example.test", "/hello-world/")
                .unwrap();
        assert_eq!(main.blog_id, 1);
        assert_eq!(main.strip_path_prefix, "");
        assert_eq!(main.strip_from_path("/hello-world/"), "/hello-world/");

        let sub = ms_load_current_site_and_network(
            &mut ctx,
            &cfg,
            "example.test",
            "/site2/wp-admin/edit.php",
        )
        .unwrap();
        assert_eq!(sub.blog_id, 2);
        assert_eq!(sub.strip_path_prefix, "/site2");
        assert_eq!(
            sub.strip_from_path("/site2/wp-admin/edit.php"),
            "/wp-admin/edit.php"
        );
        assert_eq!(sub.strip_from_path("/site2"), "/");
        assert_eq!(sub.strip_from_path("/site2/"), "/");
    }

    #[test]
    fn resolves_subdomain_sites() {
        let mut ctx = MockMsCtx::new(
            vec![net_row(1, "example.test", "/")],
            vec![
                site_row(1, 1, "example.test", "/"),
                site_row(2, 1, "blog2.example.test", "/"),
            ],
        );
        let cfg = MsBootstrapConfig {
            subdomain_install: true,
            domain_current_site: Some("example.test".into()),
            ..Default::default()
        };

        let sub = ms_load_current_site_and_network(
            &mut ctx,
            &cfg,
            "blog2.example.test",
            "/wp-json/wp/v2/posts",
        )
        .unwrap();
        assert_eq!(sub.blog_id, 2);
        assert_eq!(sub.strip_path_prefix, "");
        assert_eq!(sub.status, SiteStatus::Active);

        let missing =
            ms_load_current_site_and_network(&mut ctx, &cfg, "unknown.example.test", "/").unwrap();
        assert_eq!(missing.status, SiteStatus::NotFound);
    }

    #[test]
    fn domain_candidates_handle_ports_and_www() {
        assert_eq!(
            domain_candidates("www.example.test:80"),
            vec!["www.example.test", "example.test"]
        );
        assert_eq!(
            domain_candidates("127.0.0.1:8101"),
            vec!["127.0.0.1:8101", "127.0.0.1"]
        );
    }
}
