//! wp-includes/class-wp.php::parse_request, query_posts and handle_404 for a
//! plain-permalink site. Rewrite-rule matching is not ported: a configured
//! permalink structure is an explicit error.
use crate::rewrite::{Rewrite, match_rule, wp_rewrite_rules};
use crate::wp_query::{WpQuery, post_field, queried_term_exists};
use crate::{QueryContext, QueryError, empty, get, int, key, php_string, text};
use wprs_hooks::{apply_filters, apply_filters_deprecated, do_action};
use wprs_model::registry;
use wprs_php::{Key, PhpArray, Value};

pub const PUBLIC_QUERY_VARS: &[&str] = &[
    "m",
    "p",
    "posts",
    "w",
    "cat",
    "withcomments",
    "withoutcomments",
    "s",
    "search",
    "exact",
    "sentence",
    "calendar",
    "page",
    "paged",
    "more",
    "tb",
    "pb",
    "author",
    "order",
    "orderby",
    "year",
    "monthnum",
    "day",
    "hour",
    "minute",
    "second",
    "name",
    "category_name",
    "tag",
    "feed",
    "author_name",
    "pagename",
    "page_id",
    "error",
    "attachment",
    "attachment_id",
    "subpost",
    "subpost_id",
    "preview",
    "robots",
    "favicon",
    "taxonomy",
    "term",
    "cpage",
    "post_type",
    "embed",
    "post_format",
    "rest_route",
    "sitemap",
    "sitemap-subtype",
    "sitemap-stylesheet",
];
pub const PRIVATE_QUERY_VARS: &[&str] = &[
    "offset",
    "posts_per_page",
    "posts_per_archive_page",
    "showposts",
    "nopaging",
    "post_type",
    "post_status",
    "category__in",
    "category__not_in",
    "category__and",
    "tag__in",
    "tag__not_in",
    "tag__and",
    "tag_slug__in",
    "tag_slug__and",
    "tag_id",
    "post_mime_type",
    "perm",
    "comments_per_page",
    "post__in",
    "post__not_in",
    "post_parent",
    "post_parent__in",
    "post_parent__not_in",
    "title",
    "fields",
];

#[derive(Debug, Clone, Default)]
pub struct Wp {
    pub query_vars: PhpArray,
    pub query_string: String,
    /// The HTTP status handle_404 chose.
    pub status: u16,
    /// `$wp->request`, `matched_rule`, `matched_query`, `did_permalink`.
    pub request: String,
    pub matched_rule: Option<String>,
    pub matched_query: Option<String>,
    pub did_permalink: bool,
}

/// The request's `$_GET`/`$_POST` superglobals as parsed by PHP.
pub struct Request<'a> {
    pub get: &'a PhpArray,
    pub post: &'a PhpArray,
    /// The path of REQUEST_URI (without the query string), as sent.
    pub path: &'a str,
    /// $_SERVER['PHP_SELF'] without its leading slash: `index.php`, or the
    /// entry point requested directly (wp-trackback.php).
    pub script: &'a str,
}

fn string_cast(value: &Value) -> Result<Value, QueryError> {
    Ok(match value {
        Value::Array(list) => {
            let mut out = PhpArray::new();
            for (k, v) in list.iter() {
                let v = match v {
                    Value::Array(_) | Value::Object { .. } | Value::Null => v.clone(),
                    v => Value::String(php_string(Some(v))?),
                };
                out.insert(k.clone(), v);
            }
            Value::Array(out)
        }
        value => Value::String(php_string(Some(value))?),
    })
}

impl Wp {
    /// WP::parse_request with no extra query vars.
    pub fn parse_request<C: QueryContext>(
        &mut self,
        ctx: &mut C,
        request: &Request<'_>,
    ) -> Result<bool, QueryError> {
        if !apply_filters(ctx, "do_parse_request", Value::Bool(true), &[]).to_bool() {
            return Ok(false);
        }
        self.query_vars = PhpArray::new();
        let (perma_query_vars, mut error, unset_get_error) = self.match_rewrite(ctx, request)?;
        let mut list = PhpArray::new();
        for (i, name) in PUBLIC_QUERY_VARS.iter().enumerate() {
            list.insert(Key::Int(i as i64), text(name.as_bytes()));
        }
        let public: Vec<Vec<u8>> = match apply_filters(ctx, "query_vars", Value::Array(list), &[]) {
            Value::Array(list) => list
                .iter()
                .filter_map(|(_, v)| match v {
                    Value::String(s) => Some(s.clone()),
                    _ => None,
                })
                .collect(),
            _ => {
                return Err(QueryError::Unsupported(
                    "non-array query_vars filter result",
                ));
            }
        };
        let post_type_vars: Vec<(&str, &str)> = registry::POST_TYPES
            .iter()
            .filter(|t| registry::is_post_type_viewable(t))
            .filter_map(|t| t.query_var.map(|v| (v, t.name)))
            .collect();
        for var in &public {
            let name = Key::from_bytes(var.clone());
            // match_rewrite unset( $_GET['error'] ) for a matched rule or an
            // empty (or self) request path.
            let from_get = request
                .get
                .get(&name)
                .filter(|v| !matches!(v, Value::Null))
                .filter(|_| !(unset_get_error && var.as_slice() == b"error"));
            let from_post = request
                .post
                .get(&name)
                .filter(|v| !matches!(v, Value::Null));
            let from_perma = perma_query_vars
                .as_ref()
                .and_then(|vars| vars.get(&name))
                .filter(|v| !matches!(v, Value::Null));
            let value = match (from_get, from_post) {
                (Some(g), Some(p)) if g != p => {
                    return Err(QueryError::Die(
                        400,
                        "A variable mismatch has been detected.",
                    ));
                }
                (_, Some(p)) => Some(p.clone()),
                (Some(g), None) => Some(g.clone()),
                (None, None) => from_perma.cloned(),
            };
            let Some(value) = value else { continue };
            let value = if empty(Some(&value)) {
                value
            } else {
                string_cast(&value)?
            };
            let nonempty = !empty(Some(&value));
            self.query_vars.insert(name.clone(), value.clone());
            if nonempty
                && let Some((_, post_type)) = post_type_vars
                    .iter()
                    .find(|(v, _)| v.as_bytes() == var.as_slice())
            {
                self.query_vars
                    .insert(key("post_type"), text(post_type.as_bytes()));
                self.query_vars.insert(key("name"), value);
            }
        }
        for t in registry::TAXONOMIES {
            if let Some(var) = t.query_var
                && let Some(value) = self.query_vars.get(&key(var)).cloned()
            {
                match value {
                    Value::String(s) => {
                        let replaced: Vec<u8> = s
                            .iter()
                            .map(|c| if *c == b' ' { b'+' } else { *c })
                            .collect();
                        self.query_vars.insert(key(var), Value::String(replaced));
                    }
                    Value::Array(_) => {
                        return Err(QueryError::Unsupported("array taxonomy request variables"));
                    }
                    _ => {}
                }
            }
        }
        for t in registry::TAXONOMIES
            .iter()
            .filter(|t| !t.publicly_queryable)
        {
            if matches!(self.query_vars.get(&key("taxonomy")), Some(Value::String(s)) if s == t.name.as_bytes())
            {
                self.query_vars.remove(&key("taxonomy"));
                self.query_vars.remove(&key("term"));
            }
        }
        if let Some(post_type) = self.query_vars.get(&key("post_type")).cloned() {
            let queryable: Vec<&str> = registry::POST_TYPES
                .iter()
                .filter(|t| t.publicly_queryable)
                .map(|t| t.name)
                .collect();
            match post_type {
                Value::Array(_) => {
                    return Err(QueryError::Unsupported("array post_type request variables"));
                }
                Value::String(s) if queryable.iter().any(|q| q.as_bytes() == s.as_slice()) => {}
                _ => {
                    self.query_vars.remove(&key("post_type"));
                }
            }
        }
        let vars = std::mem::take(&mut self.query_vars);
        self.query_vars = resolve_numeric_slug_conflicts(ctx, vars)?;
        // Private query vars only come from extra query vars, which are absent.
        if let Some(code) = error.take() {
            self.query_vars.insert(key("error"), text(code.as_bytes()));
        }
        // post-formats.php::_post_format_request, the core `request` default.
        if let Some(format) = self.query_vars.get(&key("post_format")).cloned() {
            const SLUGS: &[&str] = &[
                "aside", "chat", "gallery", "link", "image", "quote", "status", "video", "audio",
            ];
            if let Value::String(slug) = &format
                && SLUGS.iter().any(|s| s.as_bytes() == slug.as_slice())
            {
                let value = [b"post-format-".as_slice(), slug].concat();
                self.query_vars
                    .insert(key("post_format"), Value::String(value));
            }
            let mut types = PhpArray::new();
            let object_types =
                registry::taxonomy(b"post_format").map_or(&[][..], |t| t.object_type);
            for (i, t) in object_types.iter().enumerate() {
                types.insert(Key::Int(i as i64), text(t.as_bytes()));
            }
            self.query_vars
                .insert(key("post_type"), Value::Array(types));
        }
        let vars = std::mem::take(&mut self.query_vars);
        self.query_vars = match apply_filters(ctx, "request", Value::Array(vars), &[]) {
            Value::Array(vars) => vars,
            _ => return Err(QueryError::Unsupported("non-array request filter result")),
        };
        do_action(ctx, "parse_request", &[]);
        Ok(true)
    }

    /// The rewrite half of WP::parse_request: returns `$perma_query_vars`
    /// and the pending `$error`.
    fn match_rewrite<C: QueryContext>(
        &mut self,
        ctx: &mut C,
        request: &Request<'_>,
    ) -> Result<(Option<PhpArray>, Option<&'static str>, bool), QueryError> {
        self.request.clear();
        self.matched_rule = None;
        self.matched_query = None;
        self.did_permalink = false;
        let rw = Rewrite::load(ctx)?;
        let rewrite = wp_rewrite_rules(ctx, &rw)?;
        if rewrite.0.is_empty() {
            return Ok((None, None, false));
        }
        let mut error = Some("404");
        let mut perma: Option<PhpArray> = None;
        self.did_permalink = true;
        // PATH_INFO: what follows the script name in /index.php/...
        let raw_path = request.path.as_bytes();
        let pathinfo: Vec<u8> = raw_path
            .strip_prefix(b"/index.php/")
            .map(|rest| [b"/".as_slice(), rest].concat())
            .unwrap_or_default();
        let pathinfo: Vec<u8> = replace_bytes(&pathinfo, b"%", b"%25");
        let req_uri = raw_path.to_vec();
        let mut self_script: Vec<u8> = request.script.as_bytes().to_vec();
        let home = match wprs_options::get(ctx, "home", None)? {
            Value::String(s) => String::from_utf8_lossy(&s).into_owned(),
            _ => String::new(),
        };
        let home_path = {
            let rest = home.split_once("://").map_or(home.as_str(), |(_, r)| r);
            let path = rest.find(['/', '?', '#']).map_or("", |i| &rest[i..]);
            path.split(['?', '#'])
                .next()
                .unwrap_or("")
                .trim_matches('/')
                .to_string()
        };
        let mut req_uri = trim_slashes(&replace_bytes(&req_uri, &pathinfo, b""));
        let mut pathinfo = trim_slashes(&pathinfo);
        if !home_path.is_empty() {
            let strip = |v: &[u8]| -> Vec<u8> {
                let h = home_path.as_bytes();
                if v.len() >= h.len() && v[..h.len()].eq_ignore_ascii_case(h) {
                    trim_slashes(&v[h.len()..])
                } else {
                    trim_slashes(v)
                }
            };
            req_uri = strip(&req_uri);
            pathinfo = strip(&pathinfo);
            self_script = strip(&self_script);
        }
        let requested_path: Vec<u8> =
            if !pathinfo.is_empty() && !pathinfo.ends_with(rw.index.as_bytes()) {
                pathinfo.clone()
            } else {
                if req_uri == rw.index.as_bytes() {
                    req_uri = Vec::new();
                }
                req_uri.clone()
            };
        let requested_file = req_uri.clone();
        self.request = String::from_utf8_lossy(&requested_path).into_owned();
        let mut request_match = requested_path.clone();
        let mut matched: Option<(String, Vec<Vec<u8>>, String)> = None;
        if !request_match.is_empty() {
            for (rule, query) in &rewrite.0 {
                if !requested_file.is_empty()
                    && rule.as_bytes().starts_with(&requested_file)
                    && requested_file != requested_path
                {
                    request_match =
                        [requested_file.as_slice(), b"/", requested_path.as_slice()].concat();
                }
                let caps = match_rule(rule, &request_match)
                    .or_else(|| match_rule(rule, &wprs_php::functions::urldecode(&request_match)));
                let Some(caps) = caps else { continue };
                if rw.use_verbose_page_rules
                    && let Some(n) = pagename_index(query)
                {
                    let path = caps.get(n).cloned().unwrap_or_default();
                    let Some(page) = get_page_by_path(ctx, &path, "page")? else {
                        continue;
                    };
                    let status = post_field(&page, "post_status").unwrap_or_default();
                    if let Some(st) = registry::post_status(status)
                        && !st.public
                        && !st.protected
                        && !st.private
                        && st.exclude_from_search
                    {
                        continue;
                    }
                }
                matched = Some((rule.clone(), caps, query.clone()));
                break;
            }
        }
        if let Some((rule, caps, query)) = matched {
            self.matched_rule = Some(rule);
            let query = match query.find('?') {
                Some(i) => &query[i + 1..],
                None => &query,
            };
            let query = apply_matches(query, &caps);
            self.matched_query = Some(query.clone());
            perma = wprs_php::functions::parse_str(query.as_bytes());
            if perma.is_none() {
                return Err(QueryError::Unsupported("array rewrite query variables"));
            }
            error = None;
        }
        if requested_path.is_empty() || requested_file == self_script {
            error = None;
            self.did_permalink = false;
        }
        let unset_get_error = error.is_none();
        Ok((perma, error, unset_get_error))
    }

    /// WP::build_query_string.
    pub fn build_query_string<C: QueryContext>(&mut self, ctx: &mut C) -> Result<(), QueryError> {
        let mut out = String::new();
        for (name, value) in self.query_vars.iter() {
            if matches!(value, Value::String(s) if s.is_empty()) {
                continue;
            }
            if !out.is_empty() {
                out.push('&');
            }
            if matches!(value, Value::Array(_) | Value::Object { .. } | Value::Null) {
                continue;
            }
            let name = match name {
                Key::String(s) => String::from_utf8_lossy(s).into_owned(),
                Key::Int(n) => n.to_string(),
            };
            out += &format!("{name}={}", rawurlencode(&php_string(Some(value))?));
        }
        if ctx.hooks().has("query_string", None, None).to_bool() {
            return Err(QueryError::Unsupported(
                "deprecated query_string filter adapters",
            ));
        }
        self.query_string = out;
        Ok(())
    }

    /// WP::query_posts.
    pub fn query_posts<C: QueryContext>(
        &mut self,
        ctx: &mut C,
        query: &mut WpQuery,
    ) -> Result<(), QueryError> {
        self.build_query_string(ctx)?;
        query.query(ctx, self.query_vars.clone())
    }

    /// WP::handle_404. Records the status handle_404 sends.
    pub fn handle_404<C: QueryContext>(
        &mut self,
        ctx: &mut C,
        query: &mut WpQuery,
    ) -> Result<(), QueryError> {
        if apply_filters(ctx, "pre_handle_404", Value::Bool(false), &[]) != Value::Bool(false) {
            return Ok(());
        }
        if query.flags.is_404 {
            return Ok(());
        }
        let f = query.flags;
        let mut set_404 = true;
        let stylesheet = query
            .vars
            .get(&key("sitemap-stylesheet"))
            .is_some_and(|v| !empty(Some(v)));
        if f.is_admin || f.is_robots || f.is_favicon || f.is_sitemap || stylesheet {
            set_404 = false;
        } else if !query.posts.is_empty() {
            let mut content_found = true;
            if f.is_singular && !empty(self.query_vars.get(&key("page"))) {
                let content = post_field(&query.posts[0], "post_content").unwrap_or_default();
                let next = b"<!--nextpage-->";
                let count = content.windows(next.len()).filter(|w| w == next).count();
                content_found = if count > 0 {
                    let page = php_string(self.query_vars.get(&key("page")))?;
                    let page: Vec<u8> = page.into_iter().filter(|c| *c != b'/').collect();
                    Value::String(page).to_int() <= count as i64 + 1
                } else {
                    false
                };
            }
            if f.is_posts_page && !empty(self.query_vars.get(&key("page"))) {
                content_found = false;
            }
            if content_found {
                set_404 = false;
            }
        } else if !f.is_paged {
            let author = get(&query.vars, "author");
            let author_ok = f.is_author
                && author.and_then(Value::numeric_value).is_some()
                && int(author) > 0
                && user_exists(ctx, int(author))?;
            let taxonomy_ok = (f.is_tag || f.is_category || f.is_tax || f.is_post_type_archive)
                && queried_term_exists(ctx, query)?;
            if author_ok || taxonomy_ok || f.is_home || f.is_search || f.is_feed {
                set_404 = false;
            }
        }
        if set_404 {
            let is_feed = query.flags.is_feed;
            let is_embed = query.flags.is_embed;
            query.flags = crate::wp_query::Flags {
                is_404: true,
                is_feed,
                is_embed,
                ..Default::default()
            };
            do_action(ctx, "set_404", &[]);
            self.status = 404;
        } else {
            self.status = 200;
        }
        Ok(())
    }

    /// `WP::build_query_string()` deprecated `query_string` filter (`class-wp.php:633`).
    pub fn build_query_string_filtered<C: QueryContext>(&self, ctx: &mut C, raw: &str) -> String {
        let v = apply_filters_deprecated(
            ctx,
            "query_string",
            &[Value::String(raw.as_bytes().to_vec())],
            b"2.1.0",
            b"query_vars",
            b"",
            false,
        );
        String::from_utf8_lossy(&v.to_string_bytes()).into_owned()
    }

    /// `WP::send_headers()` `wp_headers` filter and `send_headers` action (`class-wp.php:563,598`).
    pub fn send_headers_hooks<C: QueryContext>(&self, ctx: &mut C, headers: PhpArray) -> PhpArray {
        let filtered = apply_filters(ctx, "wp_headers", Value::Array(headers), &[]);
        do_action(ctx, "send_headers", &[]);
        match filtered {
            Value::Array(a) => a,
            _ => PhpArray::new(),
        }
    }

    /// `WP::main()` `wp` action (`class-wp.php:839`).
    pub fn dispatch_wp_action<C: QueryContext>(&self, ctx: &mut C) {
        do_action(ctx, "wp", &[]);
    }
}

/// user.php::is_user_member_of_blog on a single site: the user exists.
fn user_exists<C: QueryContext>(ctx: &mut C, id: i64) -> Result<bool, QueryError> {
    Ok(crate::cache::get_user(ctx, id)?.is_some())
}

/// PHP rawurlencode.
fn rawurlencode(bytes: &[u8]) -> String {
    let mut out = String::new();
    for &c in bytes {
        if c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(c));
        } else {
            out += &format!("%{c:02X}");
        }
    }
    out
}

fn replace_bytes(subject: &[u8], search: &[u8], with: &[u8]) -> Vec<u8> {
    if search.is_empty() {
        return subject.to_vec();
    }
    let mut out = Vec::with_capacity(subject.len());
    let mut i = 0;
    while i < subject.len() {
        if subject[i..].starts_with(search) {
            out.extend_from_slice(with);
            i += search.len();
        } else {
            out.push(subject[i]);
            i += 1;
        }
    }
    out
}

fn trim_slashes(value: &[u8]) -> Vec<u8> {
    let start = value.iter().position(|c| *c != b'/').unwrap_or(value.len());
    let end = value
        .iter()
        .rposition(|c| *c != b'/')
        .map_or(start, |i| i + 1);
    value[start..end.max(start)].to_vec()
}

/// preg_match('/pagename=\$matches\[([0-9]+)\]/').
fn pagename_index(query: &str) -> Option<usize> {
    let at = query.find("pagename=$matches[")? + "pagename=$matches[".len();
    let digits: String = query[at..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    if digits.is_empty() || !query[at + digits.len()..].starts_with(']') {
        return None;
    }
    digits.parse().ok()
}

/// WP_MatchesMapRegex::apply.
fn apply_matches(subject: &str, matches: &[Vec<u8>]) -> String {
    let mut out = String::new();
    let mut rest = subject;
    while let Some(at) = rest.find("$matches[") {
        let after = &rest[at + 9..];
        let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
        let valid = !digits.is_empty()
            && !digits.starts_with('0')
            && after[digits.len()..].starts_with(']');
        if valid {
            out.push_str(&rest[..at]);
            let index: usize = digits.parse().unwrap_or(usize::MAX);
            if let Some(m) = matches.get(index) {
                out.push_str(&String::from_utf8_lossy(
                    &wprs_formatting::query_arg::urlencode(m),
                ));
            }
            rest = &after[digits.len() + 1..];
        } else {
            out.push_str(&rest[..at + 9]);
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// post.php::get_page_by_path for a hierarchical post type, as a full row.
pub fn get_page_by_path<C: QueryContext>(
    ctx: &mut C,
    path: &[u8],
    post_type: &str,
) -> Result<Option<crate::Row>, QueryError> {
    let decoded = wprs_php::functions::urldecode(path);
    let encoded = wprs_formatting::query_arg::rawurlencode(&decoded);
    let encoded = replace_bytes(&replace_bytes(&encoded, b"%2F", b"/"), b"%20", b" ");
    let trimmed = trim_slashes(&encoded);
    let mut parts: Vec<Vec<u8>> = Vec::new();
    for part in trimmed.split(|c| *c == b'/') {
        parts.push(crate::wp_query::sanitize_title_for_query(ctx, part)?);
    }
    let mut quoted = Vec::new();
    for part in &parts {
        quoted.push(crate::quote(part)?);
    }
    let prefix = ctx.table_prefix();
    let rows = ctx.query_rows(&format!(
        "\n\t\tSELECT ID, post_name, post_parent, post_type\n\t\tFROM {prefix}posts\n\t\tWHERE post_name IN ({})\n\t\tAND post_type IN ('{post_type}','attachment')\n\t",
        quoted.join(",")
    ))?;
    struct P {
        id: i64,
        name: Vec<u8>,
        parent: i64,
        kind: Vec<u8>,
    }
    let pages: Vec<P> = rows
        .iter()
        .map(|r| P {
            id: int(Some(&Value::String(
                post_field(r, "ID").unwrap_or_default().to_vec(),
            ))),
            name: post_field(r, "post_name").unwrap_or_default().to_vec(),
            parent: int(Some(&Value::String(
                post_field(r, "post_parent").unwrap_or_default().to_vec(),
            ))),
            kind: post_field(r, "post_type").unwrap_or_default().to_vec(),
        })
        .collect();
    let revparts: Vec<&Vec<u8>> = parts.iter().rev().collect();
    let mut found = 0;
    for page in &pages {
        if page.name != *revparts[0] {
            continue;
        }
        let mut count = 0;
        let mut p = page;
        while p.parent != 0
            && let Some(parent) = pages.iter().find(|x| x.id == p.parent)
        {
            count += 1;
            if revparts.get(count).is_none_or(|r| parent.name != **r) {
                break;
            }
            p = parent;
        }
        if p.parent == 0 && revparts.len() == count + 1 && p.name == *revparts[count] {
            found = page.id;
            if page.kind == post_type.as_bytes() {
                break;
            }
        }
    }
    if found == 0 {
        return Ok(None);
    }
    // get_post: WP_Post::get_instance.
    let rows = ctx.query_rows(&format!(
        "SELECT * FROM {prefix}posts WHERE ID = {found} LIMIT 1"
    ))?;
    Ok(rows.into_iter().next())
}

/// rewrite.php::wp_resolve_numeric_slug_conflicts.
pub fn resolve_numeric_slug_conflicts<C: QueryContext>(
    ctx: &mut C,
    mut vars: PhpArray,
) -> Result<PhpArray, QueryError> {
    let isset = |v: &PhpArray, n: &str| v.get(&key(n)).is_some_and(|x| !matches!(x, Value::Null));
    if !isset(&vars, "year") && !isset(&vars, "monthnum") && !isset(&vars, "day") {
        return Ok(vars);
    }
    let structure = match wprs_options::get(ctx, "permalink_structure", None)? {
        Value::String(s) => String::from_utf8_lossy(&s).into_owned(),
        _ => String::new(),
    };
    let parts: Vec<&str> = structure
        .split('/')
        .filter(|p| !p.is_empty() && *p != "0")
        .collect();
    let Some(idx) = parts.iter().position(|p| *p == "%postname%") else {
        return Ok(vars);
    };
    let compare = if idx == 0 && (isset(&vars, "year") || isset(&vars, "monthnum")) {
        "year"
    } else if idx > 0
        && parts[idx - 1] == "%year%"
        && (isset(&vars, "monthnum") || isset(&vars, "day"))
    {
        "monthnum"
    } else if idx > 0 && parts[idx - 1] == "%monthnum%" && isset(&vars, "day") {
        "day"
    } else {
        return Ok(vars);
    };
    let value = match vars.get(&key(compare)) {
        Some(v) => php_string(Some(v))?,
        None => Vec::new(),
    };
    let Some(post) = get_page_by_path(ctx, &value, "post")? else {
        return Ok(vars);
    };
    let date = post_field(&post, "post_date").unwrap_or_default().to_vec();
    let year_of_post = std::str::from_utf8(date.get(0..4).unwrap_or_default())
        .ok()
        .and_then(|y| y.parse::<i64>().ok());
    let month_of_post = std::str::from_utf8(date.get(5..7).unwrap_or_default())
        .ok()
        .and_then(|y| y.parse::<i64>().ok());
    let date_ok = date.len() >= 7 && date[4] == b'-' && year_of_post.is_some();
    if date_ok && isset(&vars, "year") && (compare == "monthnum" || compare == "day") {
        if int(vars.get(&key("year"))) != year_of_post.unwrap_or(0) {
            return Ok(vars);
        }
        if compare == "day"
            && isset(&vars, "monthnum")
            && int(vars.get(&key("monthnum"))) != month_of_post.unwrap_or(0)
        {
            return Ok(vars);
        }
    }
    let maybe_page = if compare == "year" && isset(&vars, "monthnum") {
        php_string(vars.get(&key("monthnum")))?
    } else if compare == "monthnum" && isset(&vars, "day") {
        php_string(vars.get(&key("day")))?
    } else {
        Vec::new()
    };
    let maybe_page = Value::String(trim_slashes(&maybe_page)).to_int();
    let content = post_field(&post, "post_content").unwrap_or_default();
    let pages = 1 + content
        .windows(15)
        .filter(|w| *w == b"<!--nextpage-->")
        .count() as i64;
    if pages == 1 && maybe_page != 0 {
        return Ok(vars);
    }
    if pages > 1 && maybe_page > pages {
        return Ok(vars);
    }
    vars.insert(key("page"), Value::Int(maybe_page));
    vars.remove(&key("year"));
    vars.remove(&key("monthnum"));
    vars.remove(&key("day"));
    vars.insert(
        key("name"),
        Value::String(post_field(&post, "post_name").unwrap_or_default().to_vec()),
    );
    Ok(vars)
}

/// rewrite.php::url_to_postid() rewrite-rule matching branch.
///
/// Expects `normalized` to already have query/fragment stripped, scheme aligned
/// to `home`, and `www.` normalized to match `home`.
pub fn url_to_postid_rewrite<C: QueryContext>(
    ctx: &mut C,
    normalized: &[u8],
    home: &[u8],
) -> Result<i64, QueryError> {
    let rw = Rewrite::load(ctx)?;
    let rewrite = wp_rewrite_rules(ctx, &rw)?;
    if rewrite.0.is_empty() {
        return Ok(0);
    }
    let mut url = normalized.to_vec();
    if !rw.using_index_permalinks() {
        let index_prefix = [rw.index.as_bytes(), b"/"].concat();
        url = replace_bytes(&url, &index_prefix, b"");
    }
    let mut home_no_slash = home.to_vec();
    while home_no_slash.ends_with(b"/") {
        home_no_slash.pop();
    }
    let home_with_slash = [home_no_slash.as_slice(), b"/"].concat();
    let url_with_slash = if url.ends_with(b"/") {
        url.clone()
    } else {
        [url.as_slice(), b"/"].concat()
    };
    let url = if url_with_slash
        .windows(home_with_slash.len())
        .any(|w| w == home_with_slash.as_slice())
    {
        replace_bytes(&url, &home_no_slash, b"")
    } else {
        let rest = home_with_slash
            .windows(3)
            .position(|w| w == b"://")
            .map_or(home_with_slash.as_slice(), |i| &home_with_slash[i + 3..]);
        let home_path = rest
            .iter()
            .position(|b| *b == b'/')
            .map_or(b"/".as_slice(), |i| &rest[i..]);
        url_with_slash
            .strip_prefix(home_path)
            .unwrap_or(&url_with_slash)
            .to_vec()
    };
    let request = trim_slashes(&url);
    for (rule, query) in &rewrite.0 {
        let caps = match_rule(rule, &request)
            .or_else(|| match_rule(rule, &wprs_php::functions::urldecode(&request)));
        let Some(caps) = caps else { continue };
        if rw.use_verbose_page_rules
            && let Some(n) = pagename_index(query)
        {
            let path = caps.get(n).cloned().unwrap_or_default();
            let Some(page) = get_page_by_path(ctx, &path, "page")? else {
                continue;
            };
            let status = post_field(&page, "post_status").unwrap_or_default();
            if let Some(st) = registry::post_status(status)
                && !st.public
                && !st.protected
                && !st.private
                && st.exclude_from_search
            {
                continue;
            }
        }
        let query = match query.find('?') {
            Some(i) => &query[i + 1..],
            None => query.as_str(),
        };
        let query = apply_matches(query, &caps);
        let Some(parsed) = wprs_php::functions::parse_str(query.as_bytes()) else {
            return Err(QueryError::Unsupported("array rewrite query variables"));
        };
        let mut vars = PhpArray::new();
        for (k, v) in parsed.iter() {
            if let Key::String(k_bytes) = k
                && let Ok(k_str) = std::str::from_utf8(k_bytes)
                && PUBLIC_QUERY_VARS.contains(&k_str)
            {
                vars.insert(k.clone(), v.clone());
                if let Some(pt) = registry::POST_TYPES
                    .iter()
                    .find(|t| t.query_var == Some(k_str))
                {
                    vars.insert(key("post_type"), text(pt.name.as_bytes()));
                    vars.insert(key("name"), v.clone());
                }
            }
        }
        let vars = resolve_numeric_slug_conflicts(ctx, vars)?;
        let mut wq = WpQuery::default();
        wq.query(ctx, vars)?;
        if !wq.posts.is_empty() && wq.flags.is_singular {
            return Ok(crate::wp_query::post_id(&wq.posts[0]));
        }
        return Ok(0);
    }
    Ok(0)
}
