//! wp-includes/comment.php outgoing pings: `discover_pingback_server_uri`,
//! `trackback`, `do_trackbacks`, `do_all_trackbacks`, `weblog_ping` and
//! `generic_ping`.
use crate::Ctx;
use wprs_http_client as http;
use wprs_php::{Key, PhpArray, Value};

type Result<T> = std::result::Result<T, String>;

fn errstr<E: std::fmt::Debug>(e: E) -> String {
    format!("{e:?}")
}

fn args(timeout: f64) -> http::RequestArgs {
    http::RequestArgs {
        timeout: Some(timeout),
        httpversion: Some("1.0".to_owned()),
        ..Default::default()
    }
}

/// `wp_get_upload_dir()['baseurl']` for a site without the UPLOADS constant.
fn uploads_baseurl(ctx: &mut Ctx) -> Result<String> {
    let path = wprs_options::get(ctx, "upload_url_path", None).map_err(errstr)?;
    let path = path.to_string_bytes();
    if !path.is_empty() {
        return Ok(String::from_utf8_lossy(&path).into_owned());
    }
    let site = crate::login::site_url(ctx, "", None).map_err(errstr)?;
    Ok(format!(
        "{}/wp-content/uploads",
        String::from_utf8_lossy(&site)
    ))
}

/// `discover_pingback_server_uri( $url )`.
pub(crate) fn discover_pingback_server_uri(ctx: &mut Ctx, url: &str) -> Result<Option<String>> {
    if matches!(
        wprs_formatting::url_parse::wp_parse_url(url.as_bytes(), -1),
        Value::Array(parts) if parts.get(&Key::from_bytes(b"host".to_vec())).is_none()
    ) || !matches!(
        wprs_formatting::url_parse::wp_parse_url(url.as_bytes(), -1),
        Value::Array(_)
    ) {
        return Ok(None);
    }
    // Do not search for a pingback server on our own uploads.
    if url.starts_with(&uploads_baseurl(ctx)?) {
        return Ok(None);
    }
    let Ok(response) = http::wp_safe_remote_head(ctx, url, args(2.0)) else {
        return Ok(None);
    };
    let header = |response: &http::HttpResponse, name: &str| {
        http::wp_remote_retrieve_header(response, name).map(|v| v.as_str().to_owned())
    };
    if let Some(pingback) = header(&response, "X-Pingback").filter(|v| !v.is_empty() && v != "0") {
        return Ok(Some(pingback));
    }
    // Not an (x)html, sgml, or xml page, no use going further.
    let content_type = header(&response, "Content-Type").unwrap_or_default();
    if matches!(
        wprs_php::pcre::preg_match(b"#(image|audio|video|model)/#is", content_type.as_bytes()),
        Ok(Some(_))
    ) {
        return Ok(None);
    }
    let Ok(response) = http::wp_safe_remote_get(ctx, url, args(2.0)) else {
        return Ok(None);
    };
    let contents = http::wp_remote_retrieve_body(&response);
    let find = |needle: &[u8], from: usize| {
        contents
            .get(from..)
            .and_then(|rest| rest.windows(needle.len()).position(|w| w == needle))
            .map(|at| at + from)
    };
    // strpos() results of 0 are falsy: only offsets above zero count.
    let dquote = find(b"rel=\"pingback\"", 0).filter(|at| *at > 0);
    let squote = find(b"rel='pingback'", 0).filter(|at| *at > 0);
    if dquote.is_some() || squote.is_some() {
        let (quote, offset) = match dquote {
            Some(at) => (b'"', at),
            None => (b'\'', squote.unwrap_or(0)),
        };
        // $pingback_href_pos is false when href= is missing: false + 6 = 6.
        let href = find(b"href=", offset).unwrap_or(0);
        let start = href + 6;
        let end = contents
            .get(start..)
            .and_then(|rest| rest.iter().position(|b| *b == quote))
            .map(|at| at + start);
        // strpos() false is 0 in the subtraction.
        let length = end.unwrap_or(0) as i64 - start as i64;
        if length > 0 {
            return Ok(Some(
                String::from_utf8_lossy(&contents[start..start + length as usize]).into_owned(),
            ));
        }
    }
    Ok(None)
}

fn execute(ctx: &mut Ctx, sql: &str) -> Result<u64> {
    ctx.database
        .execute(&mut ctx.connection, sql)
        .map_err(|e| e.to_string())
}

fn quote(value: &str) -> String {
    format!(
        "'{}'",
        String::from_utf8_lossy(&wprs_db::esc_sql(value.as_bytes()))
    )
}

/// `trackback( $trackback_url, $title, $excerpt, $post_id )`: the rows the
/// to_ping update changed, or `None` for null.
pub(crate) fn trackback(
    ctx: &mut Ctx,
    trackback_url: &str,
    title: &[u8],
    excerpt: &[u8],
    post_id: i64,
) -> Result<Option<u64>> {
    if trackback_url.is_empty() || trackback_url == "0" {
        return Ok(None);
    }
    let post = wprs_query::cache::get_post(ctx, post_id).map_err(errstr)?;
    let permalink = match post {
        Some(row) => wprs_feeds::content::get_permalink(ctx, &row).map_err(errstr)?,
        None => Vec::new(),
    };
    let blogname = wprs_options::get(ctx, "blogname", None).map_err(errstr)?;
    // http_build_query( array( title, url, blog_name, excerpt ) ).
    let encode = wprs_formatting::query_arg::urlencode;
    let mut encoded = Vec::new();
    for (index, (key, value)) in [
        ("title", title.to_vec()),
        ("url", permalink),
        ("blog_name", blogname.to_string_bytes()),
        ("excerpt", excerpt.to_vec()),
    ]
    .into_iter()
    .enumerate()
    {
        if index > 0 {
            encoded.push(b'&');
        }
        encoded.extend(encode(key.as_bytes()));
        encoded.push(b'=');
        encoded.extend(encode(&value));
    }
    let mut options = args(10.0);
    options.body = Some(encoded);
    options.headers.push((
        "Content-Type".to_owned(),
        "application/x-www-form-urlencoded".to_owned(),
    ));
    if http::wp_safe_remote_post(ctx, trackback_url, options).is_err() {
        return Ok(None);
    }
    let prefix = ctx.database.prefix().to_string();
    execute(
        ctx,
        &format!(
            "UPDATE {prefix}posts SET pinged = CONCAT(pinged, '\\n', {}) WHERE ID = {post_id}",
            quote(trackback_url)
        ),
    )?;
    execute(
        ctx,
        &format!(
            "UPDATE {prefix}posts SET to_ping = TRIM(REPLACE(to_ping, {}, '')) WHERE ID = {post_id}",
            quote(trackback_url)
        ),
    )
    .map(Some)
}

/// `trackback_url_list( $tb_list, $post_id )`: trackbacks to a comma-separated
/// list, with an excerpt of at most 255 bytes.
pub(crate) fn trackback_url_list(ctx: &mut Ctx, tb_list: &[u8], post_id: i64) -> Result<()> {
    if tb_list.is_empty() || tb_list == b"0" {
        return Ok(());
    }
    let Some(post) = wprs_query::cache::get_post(ctx, post_id).map_err(errstr)? else {
        return Ok(());
    };
    let field = |name: &str| wprs_feeds::content::field(&post, name);
    let source = match field("post_excerpt") {
        excerpt if !excerpt.is_empty() && excerpt != b"0" => excerpt,
        _ => field("post_content"),
    };
    let mut excerpt = wprs_php::tags::strip_tags(&source).to_vec();
    if excerpt.len() > 255 {
        excerpt.truncate(252);
        excerpt.extend_from_slice(b"&hellip;");
    }
    let title = wprs_formatting::comment::stripslashes(&field("post_title"));
    for url in tb_list.split(|b| *b == b',') {
        let url = wprs_php::functions::trim_default(url);
        let url = std::str::from_utf8(url).map_err(|_| "non-UTF-8 trackback URL")?;
        trackback(ctx, url, &title, &excerpt, post_id)?;
    }
    Ok(())
}

/// `do_trackbacks( $post )`: `Value::Bool(false)` for no post, null otherwise.
pub(crate) fn do_trackbacks(ctx: &mut Ctx, post_id: i64) -> Result<Value> {
    let Some(row) = wprs_query::cache::get_post(ctx, post_id).map_err(errstr)? else {
        return Ok(Value::Bool(false));
    };
    let field = |name: &str| wprs_feeds::content::field(&row, name);
    let split = |bytes: &[u8]| -> Vec<Vec<u8>> {
        bytes
            .split(|b| matches!(b, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r'))
            .filter(|part| !part.is_empty())
            .map(<[u8]>::to_vec)
            .collect()
    };
    let as_array = |parts: Vec<Vec<u8>>| {
        let mut array = PhpArray::new();
        for (i, part) in parts.into_iter().enumerate() {
            array.insert(Key::Int(i as i64), Value::String(part));
        }
        Value::Array(array)
    };
    // get_to_ping(): sanitize_trackback_urls(), then the get_to_ping filter.
    let sanitized = wprs_formatting::links::sanitize_trackback_urls(ctx, &field("to_ping"))
        .map_err(errstr)?
        .to_string_bytes();
    let to_ping = wprs_hooks::apply_filters(ctx, "get_to_ping", as_array(split(&sanitized)), &[]);
    // get_pung(): the whitespace-split column, then the get_pung filter.
    let trimmed = wprs_php::functions::trim_default(&field("pinged")).to_vec();
    let pinged = wprs_hooks::apply_filters(ctx, "get_pung", as_array(split(&trimmed)), &[]);
    let list = |value: &Value| -> Vec<Vec<u8>> {
        match value {
            Value::Array(a) => a.iter().map(|(_, v)| v.to_string_bytes()).collect(),
            _ => Vec::new(),
        }
    };
    let (to_ping, mut pinged) = (list(&to_ping), list(&pinged));
    let prefix = ctx.database.prefix().to_string();
    let id = row_int(&row, "ID");
    if to_ping.is_empty() {
        execute(
            ctx,
            &format!("UPDATE {prefix}posts SET to_ping = '' WHERE ID = {id}"),
        )?;
        return Ok(Value::Null);
    }
    let excerpt = if field("post_excerpt").is_empty() {
        wprs_feeds::content::the_content(ctx, &field("post_content")).map_err(errstr)?
    } else {
        wprs_feeds::content::the_excerpt(ctx, &field("post_excerpt")).map_err(errstr)?
    };
    let excerpt = wprs_feeds::content::replace(&excerpt, b"]]>", b"]]&gt;");
    let excerpt = wprs_formatting::strings::wp_html_excerpt::<()>(&excerpt, 252, b"&#8230;")
        .map_err(|_| "wp_html_excerpt".to_owned())?;
    let title = wprs_feeds::content::get_the_title(ctx, &row).map_err(errstr)?;
    let title = wprs_php::tags::strip_tags(&title);
    for tb_ping in to_ping {
        let tb_ping = wprs_php::functions::trim_default(&tb_ping).to_vec();
        if !pinged.contains(&tb_ping) {
            let url = String::from_utf8_lossy(&tb_ping).into_owned();
            trackback(ctx, &url, &title, &excerpt, id)?;
            pinged.push(tb_ping);
        } else {
            execute(
                ctx,
                &format!(
                    "UPDATE {prefix}posts SET to_ping = TRIM(REPLACE(to_ping, {}, '')) WHERE ID = {id}",
                    quote(&String::from_utf8_lossy(&tb_ping))
                ),
            )?;
        }
    }
    Ok(Value::Null)
}

fn row_int(row: &wprs_query::Row, name: &str) -> i64 {
    Value::String(wprs_feeds::content::field(row, name)).to_int()
}

/// The `to_ping` and `pinged` columns of a post, as the oracle reports them.
fn ping_state(ctx: &mut Ctx, id: i64) -> Result<serde_json::Value> {
    let prefix = ctx.database.prefix().to_string();
    let rows = ctx
        .database
        .query_rows(
            &mut ctx.connection,
            &format!("SELECT to_ping, pinged FROM {prefix}posts WHERE ID = {id}"),
        )
        .map_err(|e| e.to_string())?;
    let mut out = serde_json::Map::new();
    for (name, value) in rows.into_iter().next().unwrap_or_default() {
        out.insert(
            name,
            serde_json::Value::String(
                String::from_utf8_lossy(&value.unwrap_or_default()).into_owned(),
            ),
        );
    }
    Ok(serde_json::Value::Object(out))
}

/// Puts a seeded post's `to_ping` and `pinged` columns where the scenario wants them.
fn ping_reset(ctx: &mut Ctx, sc: &serde_json::Value) -> Result<i64> {
    let id = sc["post"].as_i64().unwrap_or(0);
    let prefix = ctx.database.prefix().to_string();
    execute(
        ctx,
        &format!(
            "UPDATE {prefix}posts SET to_ping = {}, pinged = {} WHERE ID = {id}",
            quote(sc["to_ping"].as_str().unwrap_or("")),
            quote(sc["pinged"].as_str().unwrap_or(""))
        ),
    )?;
    wprs_query::cache::clean_post_cache(ctx, &[id]);
    Ok(id)
}

/// The oracle's `wprs_trackback( $scenario )`.
pub(crate) fn scenario_trackback(
    ctx: &mut Ctx,
    args: &[serde_json::Value],
) -> Result<serde_json::Value> {
    let sc = args.first().unwrap_or(&serde_json::Value::Null);
    let id = ping_reset(ctx, sc)?;
    let ret = trackback(
        ctx,
        sc["url"].as_str().unwrap_or(""),
        sc["title"].as_str().unwrap_or("").as_bytes(),
        sc["excerpt"].as_str().unwrap_or("").as_bytes(),
        id,
    )?;
    Ok(serde_json::json!({"ret": ret, "state": ping_state(ctx, id)?}))
}

/// The oracle's `wprs_do_trackbacks( $scenario )`.
pub(crate) fn scenario_do_trackbacks(
    ctx: &mut Ctx,
    args: &[serde_json::Value],
) -> Result<serde_json::Value> {
    let sc = args.first().unwrap_or(&serde_json::Value::Null);
    let id = ping_reset(ctx, sc)?;
    let post = if sc["missing"].as_bool() == Some(true) {
        99_999_999
    } else {
        id
    };
    let ret = do_trackbacks(ctx, post)?;
    let ret = match ret {
        Value::Bool(b) => serde_json::json!(b),
        _ => serde_json::Value::Null,
    };
    Ok(serde_json::json!({"ret": ret, "state": ping_state(ctx, id)?}))
}

/// The oracle's `wprs_ping_setup( $port )`: lets the safe HTTP functions reach a
/// loopback fixture server (`http_request_host_is_external`,
/// `http_allowed_safe_ports`).
pub(crate) fn allow_loopback_port(ctx: &mut Ctx, port: i64) {
    use std::sync::Arc;
    ctx.hooks.add(
        "http_request_host_is_external",
        "wprs_ping_external",
        10,
        wprs_hooks::Callback {
            function: Arc::new(|_, _| Value::Bool(true)),
            accepted_args: 3,
        },
    );
    ctx.hooks.add(
        "http_allowed_safe_ports",
        "wprs_ping_ports",
        10,
        wprs_hooks::Callback {
            function: Arc::new(move |_, args| {
                let mut ports = match args.first() {
                    Some(Value::Array(ports)) => ports.clone(),
                    _ => PhpArray::new(),
                };
                let next = ports.iter().count() as i64;
                ports.insert(Key::Int(next), Value::Int(port));
                Value::Array(ports)
            }),
            accepted_args: 3,
        },
    );
}

/// `do_all_trackbacks()`: every published post carrying `_trackbackme` loses the
/// flag (newest first) and gets `do_trackbacks()`.
pub(crate) fn do_all_trackbacks(ctx: &mut Ctx) -> Result<()> {
    let prefix = ctx.database.prefix().to_string();
    let types = wprs_model::registry::POST_TYPES
        .iter()
        .map(|t| format!("'{}'", t.name))
        .collect::<Vec<_>>()
        .join(", ");
    let ids = wprs_query::QueryContext::query_column(
        ctx,
        &format!(
            "SELECT {prefix}posts.ID FROM {prefix}posts INNER JOIN {prefix}postmeta ON ( {prefix}posts.ID = {prefix}postmeta.post_id ) \
             WHERE 1=1 AND ( {prefix}postmeta.meta_key = '_trackbackme' ) AND {prefix}posts.post_type IN ({types}) \
             AND (({prefix}posts.post_status = 'publish')) GROUP BY {prefix}posts.ID ORDER BY {prefix}posts.post_date DESC"
        ),
    )
    .map_err(errstr)?;
    for id in ids {
        let id: i64 = String::from_utf8_lossy(&id).parse().map_err(errstr)?;
        execute(
            ctx,
            &format!(
                "DELETE FROM {prefix}postmeta WHERE post_id = {id} AND meta_key = '_trackbackme'"
            ),
        )?;
        wprs_query::cache::clean_post_cache(ctx, &[id]);
        do_trackbacks(ctx, id)?;
    }
    Ok(())
}

/// The oracle's `wprs_do_all_trackbacks( $scenario )`: which seeded posts carry
/// the `_trackbackme` flag, then the state of all three afterwards.
pub(crate) fn scenario_do_all_trackbacks(
    ctx: &mut Ctx,
    args: &[serde_json::Value],
) -> Result<serde_json::Value> {
    let sc = args.first().unwrap_or(&serde_json::Value::Null);
    let prefix = ctx.database.prefix().to_string();
    execute(
        ctx,
        &format!(
            "DELETE FROM {prefix}postmeta WHERE post_id BETWEEN 9201 AND 9203 AND meta_key = '_trackbackme'"
        ),
    )?;
    let mut states = Vec::new();
    for post in 9201..=9203 {
        let key = post.to_string();
        let post_sc = serde_json::json!({
            "post": post,
            "to_ping": sc["to_ping"][&key].as_str().unwrap_or(""),
            "pinged": sc["pinged"][&key].as_str().unwrap_or(""),
        });
        ping_reset(ctx, &post_sc)?;
        if sc["flagged"]
            .as_array()
            .is_some_and(|f| f.iter().any(|p| p.as_i64() == Some(post)))
        {
            execute(
                ctx,
                &format!(
                    "INSERT INTO {prefix}postmeta (post_id, meta_key, meta_value) VALUES ({post}, '_trackbackme', '1')"
                ),
            )?;
        }
    }
    do_all_trackbacks(ctx)?;
    for post in 9201..=9203 {
        let left = wprs_query::QueryContext::query_column(
            ctx,
            &format!("SELECT COUNT(*) FROM {prefix}postmeta WHERE post_id = {post} AND meta_key = '_trackbackme'"),
        )
        .map_err(errstr)?;
        states.push(serde_json::json!({
            "state": ping_state(ctx, post)?,
            "flag": String::from_utf8_lossy(left.first().map_or(b"0".as_slice(), Vec::as_slice)),
        }));
    }
    Ok(serde_json::Value::Array(states))
}

/// `weblog_ping( $server, $path )`: `weblogUpdates.extendedPing`, then a plain
/// `weblogUpdates.ping` when the extended one fails.
pub(crate) fn weblog_ping(ctx: &mut Ctx, server: &str, path: &str) -> Result<()> {
    use wprs_http_client::ixr::{Client, Param};
    let blank = path
        .trim_matches(|c| matches!(c, ' ' | '\t' | '\n' | '\r' | '\0' | '\x0b'))
        .is_empty();
    let path = if blank || path == "/" {
        None
    } else {
        Some(path)
    };
    let mut client = Client::new(server, path);
    client.timeout = Some(3.0);
    client.useragent = format!(
        "{} -- WordPress/{}",
        client.useragent,
        wprs_feeds::FeedContext::version(ctx)
    );
    let home = wprs_feeds::content::home_url(ctx, b"").map_err(errstr)?;
    let home = wprs_formatting::strings::trailingslashit(&home);
    let option = |ctx: &mut Ctx, name: &str| -> Result<Param> {
        Ok(match wprs_options::get(ctx, name, None).map_err(errstr)? {
            Value::Bool(b) => Param::Bool(b),
            Value::Int(i) => Param::Int(i),
            other => Param::Str(other.to_string_bytes()),
        })
    };
    let blogname = option(ctx, "blogname")?;
    let rss2 = wprs_theme::classic::general::get_bloginfo(ctx, "rss2_url").map_err(errstr)?;
    if !client.query(
        ctx,
        "weblogUpdates.extendedPing",
        &[blogname, Param::Str(home.clone()), Param::Str(rss2)],
    ) {
        let blogname = option(ctx, "blogname")?;
        client.query(ctx, "weblogUpdates.ping", &[blogname, Param::Str(home)]);
    }
    Ok(())
}

/// `generic_ping( $post_id )`: every non-empty `ping_sites` line gets a
/// `weblog_ping()`; returns the post id.
pub(crate) fn generic_ping(ctx: &mut Ctx, post_id: i64) -> Result<i64> {
    let services = wprs_options::get(ctx, "ping_sites", None).map_err(errstr)?;
    let services = services.to_string_bytes();
    for service in services.split(|b| *b == b'\n') {
        let service = String::from_utf8_lossy(service).into_owned();
        let service =
            service.trim_matches(|c| matches!(c, ' ' | '\t' | '\n' | '\r' | '\0' | '\x0b'));
        if !service.is_empty() {
            weblog_ping(ctx, service, "")?;
        }
    }
    Ok(post_id)
}

/// The oracle's `wprs_weblog_ping( $scenario )`: sets `blogname` and
/// `ping_sites`, pings, and returns the option values it saw back.
pub(crate) fn scenario_weblog_ping(
    ctx: &mut Ctx,
    args: &[serde_json::Value],
) -> Result<serde_json::Value> {
    let sc = args.first().unwrap_or(&serde_json::Value::Null);
    // The scenario's options are restored afterwards, as in the oracle, so that they do not
    // outlive the case.
    let mut saved: Vec<(&str, Value)> = Vec::new();
    for (name, key) in [("blogname", "blogname"), ("ping_sites", "sites")] {
        if let Some(value) = sc[key].as_str() {
            saved.push((name, wprs_options::get(ctx, name, None).map_err(errstr)?));
            wprs_options::update(
                ctx,
                name,
                Value::String(value.as_bytes().to_vec()),
                &Value::Null,
            )
            .map_err(errstr)?;
        }
    }
    let result = if sc["generic"].as_bool() == Some(true) {
        generic_ping(ctx, sc["post"].as_i64().unwrap_or(0)).map(|id| serde_json::json!({"ret": id}))
    } else {
        weblog_ping(
            ctx,
            sc["server"].as_str().unwrap_or(""),
            sc["path"].as_str().unwrap_or(""),
        )
        .map(|()| serde_json::json!({"ret": null}))
    };
    for (name, value) in saved {
        wprs_options::update(ctx, name, value, &Value::Null).map_err(errstr)?;
    }
    result
}

/// `pingback( $content, $post )`: discovers pingback endpoints for eligible links in a post,
/// sends `pingback.ping` via `WP_HTTP_IXR_Client`, calls `add_ping()` on success or fault 48,
/// and returns an associative array of `url => bool`.
pub(crate) fn pingback(ctx: &mut Ctx, content: &[u8], post_id: i64) -> Result<PhpArray> {
    use wprs_http_client::ixr_client::WpHttpIxrClient;

    let Some(post) = wprs_query::cache::get_post(ctx, post_id).map_err(errstr)? else {
        return Ok(PhpArray::new());
    };
    let field = |name: &str| wprs_feeds::content::field(&post, name);
    let id = row_int(&post, "ID");

    let split = |bytes: &[u8]| -> Vec<Vec<u8>> {
        bytes
            .split(|b| matches!(b, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r'))
            .filter(|part| !part.is_empty())
            .map(<[u8]>::to_vec)
            .collect()
    };
    let as_array = |parts: Vec<Vec<u8>>| {
        let mut array = PhpArray::new();
        for (i, part) in parts.into_iter().enumerate() {
            array.insert(Key::Int(i as i64), Value::String(part));
        }
        Value::Array(array)
    };
    let trimmed = wprs_php::functions::trim_default(&field("pinged")).to_vec();
    let pung_val = wprs_hooks::apply_filters(ctx, "get_pung", as_array(split(&trimmed)), &[]);
    let pung: Vec<Vec<u8>> = match &pung_val {
        Value::Array(a) => a.iter().map(|(_, v)| v.to_string_bytes()).collect(),
        _ => Vec::new(),
    };

    let content_bytes = if content.is_empty() || content == b"0" {
        field("post_content")
    } else {
        content.to_vec()
    };

    let post_links_temp = wprs_formatting::query_arg::wp_extract_urls(&content_bytes);
    let mut post_links: Vec<Vec<u8>> = Vec::new();
    for link_test in post_links_temp {
        if pung.contains(&link_test) {
            continue;
        }
        let target_id = wprs_rest::oembed::url_to_postid(ctx, &link_test).unwrap_or(0);
        if target_id == id {
            continue;
        }
        if wprs_rest::query_api::is_local_attachment(ctx, &link_test).unwrap_or(false) {
            continue;
        }
        if let Value::Array(parts) = wprs_formatting::url_parse::php_parse_url(&link_test) {
            let has_query = parts.get(&Key::from_bytes(b"query".to_vec())).is_some();
            let has_nonroot_path = match parts.get(&Key::from_bytes(b"path".to_vec())) {
                Some(Value::String(p)) => p != b"/" && !p.is_empty(),
                _ => false,
            };
            if has_query || has_nonroot_path {
                post_links.push(link_test);
            }
        }
    }

    // array_unique( $post_links ) preserving first occurrence order.
    let mut unique_links: Vec<Vec<u8>> = Vec::new();
    for link in post_links {
        if !unique_links.contains(&link) {
            unique_links.push(link);
        }
    }

    wprs_hooks::do_action(
        ctx,
        "pre_ping",
        &[as_array(unique_links.clone()), pung_val, Value::Int(id)],
    );

    let mut ping_status = PhpArray::new();
    for pagelinkedto_bytes in unique_links {
        let pagelinkedto = String::from_utf8_lossy(&pagelinkedto_bytes).into_owned();
        if let Some(pingback_server_url) = discover_pingback_server_uri(ctx, &pagelinkedto)? {
            let pagelinkedfrom = wprs_feeds::content::get_permalink(ctx, &post).map_err(errstr)?;
            let mut client = WpHttpIxrClient::new(
                &pingback_server_url,
                Value::Bool(false),
                Value::Bool(false),
                Value::Int(15),
            );
            client.timeout = Value::Int(3);
            let base_ua = client.useragent.clone();
            let concat_ua = format!(
                "{base_ua} -- WordPress/{}",
                wprs_feeds::FeedContext::version(ctx)
            );
            let filtered_ua = wprs_hooks::apply_filters(
                ctx,
                "pingback_useragent",
                Value::String(concat_ua.into_bytes()),
                &[
                    Value::String(base_ua.into_bytes()),
                    Value::String(pingback_server_url.as_bytes().to_vec()),
                    Value::String(pagelinkedto_bytes.clone()),
                    Value::String(pagelinkedfrom.clone()),
                ],
            );
            client.useragent = String::from_utf8_lossy(&filtered_ua.to_string_bytes()).into_owned();
            client.debug = false;

            let status = client.query(
                ctx,
                &[
                    Value::String(b"pingback.ping".to_vec()),
                    Value::String(pagelinkedfrom),
                    Value::String(pagelinkedto_bytes.clone()),
                ],
            );
            if status || client.get_error_code() == Value::Int(48) {
                wprs_rest::post_api_writes::add_ping(
                    ctx,
                    id,
                    &Value::String(pagelinkedto_bytes.clone()),
                )
                .map_err(errstr)?;
            }
            ping_status.insert(Key::from_bytes(pagelinkedto_bytes), Value::Bool(status));
        }
    }
    Ok(ping_status)
}

fn json_to_value(v: &serde_json::Value) -> Value {
    match v {
        serde_json::Value::Null => Value::Null,
        serde_json::Value::Bool(b) => Value::Bool(*b),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Value::Int(i)
            } else {
                Value::Float(n.as_f64().unwrap_or(0.0))
            }
        }
        serde_json::Value::String(s) => Value::String(s.as_bytes().to_vec()),
        serde_json::Value::Array(items) => {
            let mut a = PhpArray::new();
            for (i, item) in items.iter().enumerate() {
                a.insert(Key::Int(i as i64), json_to_value(item));
            }
            Value::Array(a)
        }
        serde_json::Value::Object(map) => {
            if map.get("__ixr_date").is_some() {
                let ts = map.get("ts").map(json_to_value).unwrap_or(Value::Int(0));
                return wprs_http_client::ixr_classes::new_date(&ts).unwrap_or(Value::Null);
            }
            let mut a = PhpArray::new();
            for (k, val) in map {
                a.insert(Key::from_bytes(k.as_bytes().to_vec()), json_to_value(val));
            }
            Value::Array(a)
        }
    }
}

fn value_to_json(v: &Value) -> serde_json::Value {
    match v {
        Value::Null => serde_json::Value::Null,
        Value::Bool(b) => serde_json::Value::Bool(*b),
        Value::Int(i) => serde_json::json!(*i),
        Value::Float(f) => serde_json::json!(*f),
        Value::String(b) => serde_json::Value::String(String::from_utf8_lossy(b).into_owned()),
        Value::Array(a) => {
            let is_seq = a
                .iter()
                .enumerate()
                .all(|(i, (k, _))| matches!(k, Key::Int(n) if *n == i as i64));
            if is_seq {
                serde_json::Value::Array(a.iter().map(|(_, val)| value_to_json(val)).collect())
            } else {
                let mut map = serde_json::Map::new();
                for (k, val) in a.iter() {
                    let key_str = match k {
                        Key::Int(i) => i.to_string(),
                        Key::String(s) => String::from_utf8_lossy(s).into_owned(),
                    };
                    map.insert(key_str, value_to_json(val));
                }
                serde_json::Value::Object(map)
            }
        }
        Value::Object { class, properties } => {
            let mut map = serde_json::Map::new();
            map.insert(
                "__class".to_owned(),
                serde_json::Value::String(class.clone()),
            );
            for (k, val) in properties.iter() {
                let key_str = match k {
                    Key::Int(i) => i.to_string(),
                    Key::String(s) => String::from_utf8_lossy(s).into_owned(),
                };
                map.insert(key_str, value_to_json(val));
            }
            serde_json::Value::Object(map)
        }
    }
}

/// The oracle's `wprs_pingback( $scenario )`.
pub(crate) fn scenario_pingback(
    ctx: &mut Ctx,
    args: &[serde_json::Value],
) -> Result<serde_json::Value> {
    use std::sync::{Arc, Mutex};
    let sc = args.first().unwrap_or(&serde_json::Value::Null);
    let id = ping_reset(ctx, sc)?;
    let post = if sc["missing"].as_bool() == Some(true) {
        99_999_999
    } else {
        id
    };
    let ua_suffix = sc["ua_suffix"].as_str().map(str::to_owned);
    if let Some(suffix) = ua_suffix.clone() {
        ctx.hooks.add(
            "pingback_useragent",
            "wprs_pb_ua_test",
            10,
            wprs_hooks::Callback {
                function: Arc::new(move |_, hook_args| {
                    let mut ua = hook_args
                        .first()
                        .map(Value::to_string_bytes)
                        .unwrap_or_default();
                    ua.extend_from_slice(suffix.as_bytes());
                    Value::String(ua)
                }),
                accepted_args: 5,
            },
        );
    }
    let pre_ping_count = Arc::new(Mutex::new(0i64));
    let count_ref = Arc::clone(&pre_ping_count);
    ctx.hooks.add(
        "pre_ping",
        "wprs_pre_ping_test",
        10,
        wprs_hooks::Callback {
            function: Arc::new(move |_, _| {
                if let Ok(mut c) = count_ref.lock() {
                    *c += 1;
                }
                Value::Null
            }),
            accepted_args: 3,
        },
    );

    let content = sc["content"].as_str().unwrap_or("");
    let res = pingback(ctx, content.as_bytes(), post);

    if ua_suffix.is_some() {
        ctx.hooks
            .remove("pingback_useragent", "wprs_pb_ua_test", 10);
    }
    ctx.hooks.remove("pre_ping", "wprs_pre_ping_test", 10);

    let status = res?;
    let pre_ping_fired = *pre_ping_count.lock().unwrap_or_else(|e| e.into_inner());
    Ok(serde_json::json!({
        "ret": value_to_json(&Value::Array(status)),
        "state": ping_state(ctx, id)?,
        "pre_ping_fired": pre_ping_fired,
    }))
}

/// The oracle's `wprs_ixr_client( $scenario )`: exercises `IXR_Client`,
/// `IXR_ClientMulticall`, and `WP_HTTP_IXR_Client` (incl. `wp_http_ixr_client_headers`).
pub(crate) fn scenario_ixr_client(
    ctx: &mut Ctx,
    args: &[serde_json::Value],
) -> Result<serde_json::Value> {
    use std::sync::Arc;
    use wprs_http_client::ixr_client::{IxrClient, IxrClientMulticall, WpHttpIxrClient};

    let sc = args.first().unwrap_or(&serde_json::Value::Null);
    let kind = sc["kind"].as_str().unwrap_or("http");
    let server = sc["server"].as_str().unwrap_or("");
    let path = sc
        .get("path")
        .map(json_to_value)
        .unwrap_or(Value::Bool(false));
    let default_port = if kind == "http" {
        Value::Bool(false)
    } else {
        Value::Int(80)
    };
    let port = sc.get("port").map(json_to_value).unwrap_or(default_port);
    let timeout = sc
        .get("timeout")
        .map(json_to_value)
        .unwrap_or(Value::Int(15));
    let use_php4 = sc["php4"].as_bool() == Some(true);
    let debug = sc["debug"].as_bool() == Some(true);
    let custom_hdr = sc["header"].as_str().map(str::to_owned);
    let filter_hdr = sc["filter_header"].as_str().map(str::to_owned);

    if let Some(fh) = filter_hdr.clone() {
        ctx.hooks.add(
            "wp_http_ixr_client_headers",
            "wprs_ixr_hdr_test",
            10,
            wprs_hooks::Callback {
                function: Arc::new(move |_, hook_args| {
                    let mut map = match hook_args.first() {
                        Some(Value::Array(a)) => a.clone(),
                        _ => PhpArray::new(),
                    };
                    map.insert(
                        Key::from_bytes(b"X-Ixr-Custom".to_vec()),
                        Value::String(fh.as_bytes().to_vec()),
                    );
                    Value::Array(map)
                }),
                accepted_args: 1,
            },
        );
    }

    let query_args: Option<Vec<Value>> = sc
        .get("query")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().map(json_to_value).collect());

    let out = match kind {
        "client" => {
            let mut client = IxrClient::new(server, path.clone(), port.clone(), timeout.clone());
            if use_php4 {
                client.IXR_Client(server, path, port, timeout);
            }
            if let Some(hv) = custom_hdr {
                client.headers.insert(
                    Key::from_bytes(b"X-Ixr-Custom".to_vec()),
                    Value::String(hv.into_bytes()),
                );
            }
            client.debug = debug;
            let q = query_args.as_deref().map(|a| client.query(a));
            let err_msg = if client.is_error() {
                Some(
                    String::from_utf8_lossy(&client.get_error_message().to_string_bytes())
                        .into_owned(),
                )
            } else {
                None
            };
            serde_json::json!({
                "server": client.server,
                "port": value_to_json(&client.port),
                "path": client.path,
                "useragent": client.useragent,
                "timeout": value_to_json(&client.timeout),
                "query": q,
                "is_error": client.is_error(),
                "error_code": if client.is_error() { value_to_json(&client.get_error_code()) } else { serde_json::Value::Null },
                "error_msg": err_msg,
                "response": if q == Some(true) { value_to_json(&client.get_response()) } else { serde_json::Value::Null },
                "debug_out": String::from_utf8_lossy(&client.debug_output),
            })
        }
        "multicall" => {
            let mut client = IxrClientMulticall::new(server, path.clone(), port.clone());
            if use_php4 {
                client.IXR_ClientMulticall(server, path, port);
            }
            if let Some(calls) = sc.get("calls").and_then(|v| v.as_array()) {
                for call in calls {
                    if let Some(cargs) = call.as_array() {
                        let vals: Vec<Value> = cargs.iter().map(json_to_value).collect();
                        client.add_call(&vals);
                    }
                }
            }
            if let Some(hv) = custom_hdr {
                client.base.headers.insert(
                    Key::from_bytes(b"X-Ixr-Custom".to_vec()),
                    Value::String(hv.into_bytes()),
                );
            }
            let do_query = sc["run_query"].as_bool() == Some(true);
            let q = if do_query { Some(client.query()) } else { None };
            serde_json::json!({
                "server": client.base.server,
                "port": value_to_json(&client.base.port),
                "path": client.base.path,
                "useragent": client.base.useragent,
                "calls": client.calls.iter().map(value_to_json).collect::<Vec<_>>(),
                "query": q,
                "is_error": client.base.is_error(),
                "error_code": if client.base.is_error() { value_to_json(&client.base.get_error_code()) } else { serde_json::Value::Null },
                "error_msg": if client.base.is_error() {
                    Some(String::from_utf8_lossy(&client.base.get_error_message().to_string_bytes()).into_owned())
                } else {
                    None
                },
                "response": if q == Some(true) { value_to_json(&client.base.get_response()) } else { serde_json::Value::Null },
            })
        }
        _ => {
            let mut client = WpHttpIxrClient::new(server, path, port, timeout);
            if let Some(hv) = custom_hdr {
                client.headers.insert(
                    Key::from_bytes(b"X-Ixr-Custom".to_vec()),
                    Value::String(hv.into_bytes()),
                );
            }
            client.debug = debug;
            let q = query_args.as_deref().map(|a| client.query(ctx, a));
            let err_msg = if client.is_error() {
                let raw = String::from_utf8_lossy(&client.get_error_message().to_string_bytes())
                    .into_owned();
                if sc["normalize_transport"].as_bool() == Some(true)
                    && raw.starts_with("transport error: http_request_failed ")
                {
                    Some("transport error: http_request_failed <detail>".to_owned())
                } else {
                    Some(raw)
                }
            } else {
                None
            };
            serde_json::json!({
                "scheme": client.scheme,
                "server": client.server,
                "port": value_to_json(&client.port),
                "path": client.path,
                "useragent": client.useragent,
                "timeout": value_to_json(&client.timeout),
                "query": q,
                "is_error": client.is_error(),
                "error_code": if client.is_error() { value_to_json(&client.get_error_code()) } else { serde_json::Value::Null },
                "error_msg": err_msg,
                "response": if q == Some(true) { value_to_json(&client.get_response()) } else { serde_json::Value::Null },
                "debug_out": String::from_utf8_lossy(&client.debug_output),
            })
        }
    };

    if filter_hdr.is_some() {
        ctx.hooks
            .remove("wp_http_ixr_client_headers", "wprs_ixr_hdr_test", 10);
    }

    Ok(out)
}

/// The oracle's `wprs_ixr_introspection( $scenario )`: exercises `IXR_IntrospectionServer`.
pub(crate) fn scenario_ixr_introspection(
    _ctx: &mut Ctx,
    args: &[serde_json::Value],
) -> Result<serde_json::Value> {
    use wprs_http_client::ixr_client::IxrIntrospectionServer;

    let sc = args.first().unwrap_or(&serde_json::Value::Null);
    let mut server = IxrIntrospectionServer::new();
    if sc["php4"].as_bool() == Some(true) {
        server.IXR_IntrospectionServer();
    }
    if let Some(adds) = sc.get("add").and_then(|v| v.as_array()) {
        for item in adds {
            let method = item["method"].as_str().unwrap_or("");
            let cb = item["callback"].as_str().unwrap_or("");
            let help = item["help"].as_str().unwrap_or("");
            let sig_strings: Vec<String> = item["sig"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            let sig_refs: Vec<&str> = sig_strings.iter().map(String::as_str).collect();
            server.add_callback(
                method,
                Value::String(cb.as_bytes().to_vec()),
                &sig_refs,
                help,
            );
        }
    }
    let op = sc["op"].as_str().unwrap_or("info");
    let now_ts = 1_700_000_000i64;
    match op {
        "info" => Ok(serde_json::json!({
            "callbacks": value_to_json(&Value::Array(server.callbacks.clone())),
            "capabilities": value_to_json(&server.get_capabilities()),
            "signatures": value_to_json(&Value::Array(server.signatures.clone())),
            "help": value_to_json(&Value::Array(server.help.clone())),
            "listMethods": value_to_json(&server.list_methods()),
        })),
        "methodHelp" => {
            let m = sc["method"].as_str().unwrap_or("");
            Ok(value_to_json(&server.method_help(m)))
        }
        "methodSignature" => {
            let m = sc["method"].as_str().unwrap_or("");
            let val = match server.method_signature(m, now_ts) {
                Value::Array(items) => {
                    let mut next = PhpArray::new();
                    for (k, item) in items.iter() {
                        if matches!(item, Value::Object { class, .. } if class == "IXR_Date") {
                            next.insert(k.clone(), Value::String(b"<IXR_Date>".to_vec()));
                        } else {
                            next.insert(k.clone(), item.clone());
                        }
                    }
                    Value::Array(next)
                }
                other => other,
            };
            Ok(value_to_json(&val))
        }
        "call" => {
            let m = sc["method"].as_str().unwrap_or("");
            server.message_method_name = sc["msg_method"].as_str().unwrap_or(m).to_owned();
            let call_args = sc
                .get("args")
                .map(json_to_value)
                .unwrap_or(Value::Array(PhpArray::new()));
            let res = server.call(m, call_args, now_ts, |cb, passed| {
                let name = String::from_utf8_lossy(&cb.to_string_bytes()).into_owned();
                match name.as_str() {
                    "wprs_ixr_cb_add" => {
                        if let Value::Array(a) = passed {
                            let x = a.get(&Key::Int(0)).map(Value::to_int).unwrap_or(0);
                            let y = a.get(&Key::Int(1)).map(Value::to_int).unwrap_or(0);
                            Some(Value::Int(x + y))
                        } else {
                            Some(Value::Int(0))
                        }
                    }
                    "wprs_ixr_cb_echo" => Some(passed),
                    _ => None,
                }
            });
            Ok(value_to_json(&res))
        }
        other => Err(format!("unknown introspection op: {other}")),
    }
}
