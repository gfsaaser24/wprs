//! `xmlrpc.php`: RSD discovery (`?rsd`), non-POST 405 refusal, and XML-RPC
//! request dispatch through [`server::WpXmlrpcServer`] (`class-wp-xmlrpc-server.php`)
//! and [`ixr_server`] (`wp-includes/IXR/class-IXR-server.php`).

mod comments;
pub(crate) mod ixr_server;
mod legacy;
mod media;
pub(crate) mod options;
pub(crate) mod pingback;
pub(crate) mod posts;
pub(crate) mod server;
pub(crate) mod terms;
pub(crate) mod types;
pub(crate) mod users;

use crate::{Ctx, login};
use wprs_feeds::Response;
use wprs_hooks::{HookContext, apply_filters, do_action};
use wprs_php::{Key, Value};

type Result<T> = std::result::Result<T, String>;

fn text(value: &[u8]) -> Value {
    Value::String(value.to_vec())
}

fn string(value: Value, what: &str) -> Result<Vec<u8>> {
    match value {
        Value::String(v) => Ok(v),
        Value::Null | Value::Bool(false) => Ok(Vec::new()),
        _ => Err(format!("non-string {what} filter results")),
    }
}

pub fn serve(ctx: &mut Ctx, query: &str) -> Result<Option<Response>> {
    // xmlrpc.php: `$_COOKIE = array();` discards cookies before bootstrap.
    ctx.cookies.clear();
    ctx.current_user = 0;

    let Some(get) = wprs_php::functions::parse_str(query.as_bytes()) else {
        return Ok(None);
    };
    if get.get(&Key::from_bytes(b"rsd".to_vec())).is_some() {
        return rsd(ctx).map(Some);
    }
    if ctx.hooks().has("status_header", None, None).to_bool() {
        return Err("status_header callbacks".into());
    }
    let server_class = apply_filters(
        ctx,
        "wp_xmlrpc_server_class",
        text(b"wp_xmlrpc_server"),
        &[],
    )
    .to_string_bytes();
    if server_class != b"wp_xmlrpc_server" {
        return Err("custom wp_xmlrpc_server_class".into());
    }
    if ctx.method != "POST" {
        // IXR_Server::serve(): status_header( 405 ); header( 'Allow: POST' );
        // header( 'Content-Type: text/plain' ), to which PHP appends its default_charset.
        return Ok(Some(Response {
            status: 405,
            headers: vec![
                ("Allow".into(), "POST".into()),
                ("Content-Type".into(), "text/plain;charset=UTF-8".into()),
            ],
            body: b"XML-RPC server accepts POST requests only.".to_vec(),
        }));
    }

    let raw_body = ctx.rest_body.0.clone();
    server::serve_post(ctx, &raw_body).map(Some)
}

/// The `?rsd` branch of xmlrpc.php with rest_output_rsd on xmlrpc_rsd_apis.
pub fn rsd(ctx: &mut Ctx) -> Result<Response> {
    let charset = string(
        wprs_options::get(ctx, "blog_charset", None).map_err(|e| e.to_string())?,
        "blog_charset",
    )?;
    // bloginfo_rss( 'url' ): home_url(), strip_tags/convert_chars (no-ops on
    // a plain URL), then get_bloginfo_rss and bloginfo_rss.
    let home = login::home_url(ctx, "")?;
    if home.iter().any(|b| matches!(b, b'<' | b'>' | b'&')) {
        return Err("RSD home URLs needing tag stripping or character conversion".into());
    }
    let home = string(
        apply_filters(ctx, "get_bloginfo_rss", text(&home), &[text(b"url")]),
        "get_bloginfo_rss",
    )?;
    let home = string(
        apply_filters(ctx, "bloginfo_rss", text(&home), &[text(b"url")]),
        "bloginfo_rss",
    )?;
    let api = login::site_url(ctx, "xmlrpc.php", Some("rpc"))?;
    let rest = match wprs_feeds::links::rest_link_header(ctx).map_err(|e| e.to_string())? {
        // rest_output_rsd prints esc_url( get_rest_url() ).
        Some((_, value)) => {
            let url = value
                .strip_prefix('<')
                .and_then(|v| v.split_once('>'))
                .map(|(url, _)| url.to_string())
                .ok_or("REST discovery link")?;
            Some(wprs_feeds::content::esc_url(ctx, url.as_bytes()).map_err(|e| e.to_string())?)
        }
        None => None,
    };
    let charset_text = String::from_utf8_lossy(&charset).into_owned();
    let mut body = format!("<?xml version=\"1.0\" encoding=\"{charset_text}\"?>").into_bytes();
    body.extend(b"<rsd version=\"1.0\" xmlns=\"http://archipelago.phrasewise.com/rsd\">\n\t<service>\n\t\t<engineName>WordPress</engineName>\n\t\t<engineLink>https://wordpress.org/</engineLink>\n\t\t<homePageLink>");
    body.extend(&home);
    body.extend(b"</homePageLink>\n\t\t<apis>\n");
    for name in ["WordPress", "Movable Type", "MetaWeblog", "Blogger"] {
        let preferred = if name == "WordPress" { "true" } else { "false" };
        body.extend(
            format!("\t\t\t<api name=\"{name}\" blogID=\"1\" preferred=\"{preferred}\" apiLink=\"")
                .as_bytes(),
        );
        body.extend(&api);
        body.extend(b"\" />\n");
    }
    body.extend(b"\t\t\t");
    if let Some(rest) = rest {
        body.extend(b"\t<api name=\"WP-API\" blogID=\"1\" preferred=\"false\" apiLink=\"");
        body.extend(&rest);
        body.extend(b"\" />\n\t\t\t");
    }
    do_action(ctx, "xmlrpc_rsd_apis", &[]);
    body.extend(b"</apis>\n\t</service>\n</rsd>\n\t");
    Ok(Response {
        status: 200,
        headers: vec![(
            "Content-Type".into(),
            format!("text/xml; charset={charset_text}"),
        )],
        body,
    })
}

/// `wp-includes/functions.php::_get_wp_die_handler()` for `XMLRPC_REQUEST`:
/// applies the `wp_die_xmlrpc_handler` filter with default `'_xmlrpc_wp_die_handler'`.
pub fn wp_die_xmlrpc_handler(ctx: &mut Ctx) -> Value {
    apply_filters(
        ctx,
        "wp_die_xmlrpc_handler",
        text(b"_xmlrpc_wp_die_handler"),
        &[],
    )
}

/// `xmlrpc.php::logIO( $io, $msg )` (deprecated since 3.4.0).
///
/// Fires `deprecated_function_run` via `_deprecated_function` and, when
/// `xmlrpc_logging` is enabled, returns the formatted log line (`"{io} - {msg}"`)
/// that PHP passes to `error_log()`.
pub fn log_io(ctx: &mut Ctx, io: &[u8], msg: &[u8], xmlrpc_logging: bool) -> Option<Vec<u8>> {
    wprs_hooks::deprecated_function(ctx, b"logIO", b"3.4.0", b"error_log()", false);
    if xmlrpc_logging {
        let mut line = Vec::with_capacity(io.len() + 3 + msg.len());
        line.extend_from_slice(io);
        line.extend_from_slice(b" - ");
        line.extend_from_slice(msg);
        Some(line)
    } else {
        None
    }
}

/// Differential scenario runner for `wprs_xmlrpc_hooks` (used by `theme:tags-pings`).
pub fn scenario_hooks(ctx: &mut Ctx, args: &[serde_json::Value]) -> Result<serde_json::Value> {
    use std::sync::{Arc, Mutex};
    use wprs_php::PhpArray;

    let sc = args.first().unwrap_or(&serde_json::Value::Null);
    let op = sc["op"].as_str().unwrap_or("");

    let add_tag_filter = |ctx: &mut Ctx, hook: &str, tag_val: &'static str| {
        ctx.hooks.add(
            hook,
            "wprs_xh_test",
            10,
            wprs_hooks::Callback {
                function: Arc::new(move |_, hook_args| {
                    let mut map = match hook_args.first() {
                        Some(Value::Array(a)) => a.clone(),
                        _ => PhpArray::new(),
                    };
                    map.insert(
                        Key::from_bytes(b"x_hook".to_vec()),
                        Value::String(tag_val.as_bytes().to_vec()),
                    );
                    Value::Array(map)
                }),
                accepted_args: 3,
            },
        );
    };

    match op {
        "ixr_message_hooks" => {
            let xml = sc["xml"].as_str().unwrap_or("");
            let limit = sc["limit"].as_i64().unwrap_or(30_000);
            let chunk = sc["chunk"].as_i64().unwrap_or(262_144);
            let seen_limit = Arc::new(Mutex::new(None::<i64>));
            let seen_chunk = Arc::new(Mutex::new(None::<i64>));
            let sl = Arc::clone(&seen_limit);
            let sc_ref = Arc::clone(&seen_chunk);
            ctx.hooks.add(
                "xmlrpc_element_limit",
                "wprs_xh_lim",
                10,
                wprs_hooks::Callback {
                    function: Arc::new(move |_, a| {
                        if let Ok(mut g) = sl.lock() {
                            *g = a.first().map(Value::to_int);
                        }
                        Value::Int(limit)
                    }),
                    accepted_args: 1,
                },
            );
            ctx.hooks.add(
                "xmlrpc_chunk_parsing_size",
                "wprs_xh_chk",
                10,
                wprs_hooks::Callback {
                    function: Arc::new(move |_, a| {
                        if let Ok(mut g) = sc_ref.lock() {
                            *g = a.first().map(Value::to_int);
                        }
                        Value::Int(chunk)
                    }),
                    accepted_args: 1,
                },
            );
            let mut msg = wprs_http_client::ixr_classes::Message::new(&Value::String(
                xml.as_bytes().to_vec(),
            ));
            let ok = msg.parse_with_hooks(ctx).unwrap_or(false);
            ctx.hooks.remove("xmlrpc_element_limit", "wprs_xh_lim", 10);
            ctx.hooks
                .remove("xmlrpc_chunk_parsing_size", "wprs_xh_chk", 10);
            Ok(serde_json::json!({
                "ok": ok,
                "method": String::from_utf8_lossy(&msg.method_name),
                "seen_limit": *seen_limit.lock().unwrap_or_else(|e| e.into_inner()),
                "seen_chunk": *seen_chunk.lock().unwrap_or_else(|e| e.into_inner()),
            }))
        }
        "xmlrpc_methods" => {
            ctx.hooks.add(
                "xmlrpc_methods",
                "wprs_xh_m",
                10,
                wprs_hooks::Callback {
                    function: Arc::new(|_, a| {
                        let mut out = PhpArray::new();
                        if let Some(Value::Array(m)) = a.first() {
                            for (k, v) in m.iter() {
                                if matches!(k, Key::String(s) if s == b"demo.sayHello") {
                                    continue;
                                }
                                out.insert(k.clone(), v.clone());
                            }
                        }
                        out.insert(
                            Key::from_bytes(b"custom.ping".to_vec()),
                            Value::String(b"this:custom_ping".to_vec()),
                        );
                        Value::Array(out)
                    }),
                    accepted_args: 1,
                },
            );
            let mut srv = server::WpXmlrpcServer::new(ctx)?;
            ctx.hooks.remove("xmlrpc_methods", "wprs_xh_m", 10);
            let has_say = srv.has_method("demo.sayHello");
            let has_custom = srv.has_method("custom.ping");
            let call_say_code = match srv.call(ctx, "demo.sayHello", PhpArray::new()) {
                ixr_server::CallOutcome::Fault(e) => Some(e.code),
                _ => None,
            };
            Ok(serde_json::json!({
                "has_say": has_say,
                "has_custom": has_custom,
                "call_say_code": call_say_code,
            }))
        }
        "xmlrpc_login_error" => {
            ctx.hooks.add(
                "xmlrpc_login_error",
                "wprs_xh_le",
                10,
                wprs_hooks::Callback {
                    function: Arc::new(|_, _| {
                        ixr_server::IxrError::new(499, "Custom login fail").to_value()
                    }),
                    accepted_args: 2,
                },
            );
            let mut srv = server::WpXmlrpcServer::new(ctx)?;
            let res = srv.login(ctx, b"no_such_user_xyz", b"wrong_pass");
            ctx.hooks.remove("xmlrpc_login_error", "wprs_xh_le", 10);
            let (code, msg) = match res {
                Err(server::LoginFailure::Fault(e)) => {
                    (e.code, String::from_utf8_lossy(&e.message).into_owned())
                }
                _ => (0, String::new()),
            };
            Ok(serde_json::json!({"code": code, "message": msg}))
        }
        "xmlrpc_blog_options" => {
            ctx.hooks.add(
                "xmlrpc_blog_options",
                "wprs_xh_bo",
                10,
                wprs_hooks::Callback {
                    function: Arc::new(|_, a| {
                        let mut map = match a.first() {
                            Some(Value::Array(m)) => m.clone(),
                            _ => PhpArray::new(),
                        };
                        let mut custom = PhpArray::new();
                        custom.insert(
                            Key::from_bytes(b"desc".to_vec()),
                            Value::String(b"Custom Opt".to_vec()),
                        );
                        custom.insert(Key::from_bytes(b"readonly".to_vec()), Value::Bool(true));
                        custom.insert(
                            Key::from_bytes(b"value".to_vec()),
                            Value::String(b"hello-opt".to_vec()),
                        );
                        map.insert(
                            Key::from_bytes(b"custom_opt".to_vec()),
                            Value::Array(custom),
                        );
                        Value::Array(map)
                    }),
                    accepted_args: 1,
                },
            );
            let srv = server::WpXmlrpcServer::new(ctx)?;
            ctx.hooks.remove("xmlrpc_blog_options", "wprs_xh_bo", 10);
            let got = options::get_options_list(
                &srv,
                ctx,
                &["custom_opt".to_owned(), "software_name".to_owned()],
            )?;
            let extract = |name: &str| match &got {
                Value::Array(m) => match m.get(&Key::from_bytes(name.as_bytes().to_vec())) {
                    Some(Value::Array(e)) => serde_json::json!({
                        "desc": e.get(&Key::from_bytes(b"desc".to_vec())).map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned()),
                        "readonly": e.get(&Key::from_bytes(b"readonly".to_vec())).map(Value::to_bool),
                        "value": e.get(&Key::from_bytes(b"value".to_vec())).map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned()),
                    }),
                    _ => serde_json::Value::Null,
                },
                _ => serde_json::Value::Null,
            };
            Ok(serde_json::json!({
                "custom_opt": extract("custom_opt"),
                "software_name": extract("software_name"),
            }))
        }
        "xmlrpc_pingback_error" => {
            ctx.hooks.add(
                "xmlrpc_pingback_error",
                "wprs_xh_pbe",
                10,
                wprs_hooks::Callback {
                    function: Arc::new(|_, a| {
                        let Some(err) = a.first().and_then(ixr_server::IxrError::from_value) else {
                            return Value::Null;
                        };
                        if err.code == 48 {
                            err.to_value()
                        } else {
                            ixr_server::IxrError::new(50, "Custom pb").to_value()
                        }
                    }),
                    accepted_args: 1,
                },
            );
            let out33 = pingback::pingback_error(ctx, 33, "Target invalid.");
            let out48 = pingback::pingback_error(ctx, 48, "Already registered.");
            ctx.hooks.remove("xmlrpc_pingback_error", "wprs_xh_pbe", 10);
            let fmt = |o: ixr_server::CallOutcome| match o {
                ixr_server::CallOutcome::Fault(e) => serde_json::json!({
                    "code": e.code,
                    "message": String::from_utf8_lossy(&e.message),
                }),
                _ => serde_json::Value::Null,
            };
            Ok(serde_json::json!({"e33": fmt(out33), "e48": fmt(out48)}))
        }
        "xmlrpc_prepare_all" => {
            add_tag_filter(ctx, "xmlrpc_prepare_post", "post");
            add_tag_filter(ctx, "xmlrpc_prepare_page", "page");
            add_tag_filter(ctx, "xmlrpc_prepare_media_item", "media");
            add_tag_filter(ctx, "xmlrpc_prepare_post_type", "post_type");
            add_tag_filter(ctx, "xmlrpc_prepare_taxonomy", "taxonomy");
            add_tag_filter(ctx, "xmlrpc_prepare_term", "term");
            add_tag_filter(ctx, "xmlrpc_prepare_user", "user");
            add_tag_filter(ctx, "xmlrpc_prepare_comment", "comment");

            let tag_of = |v: Result<Value>| -> Result<Option<String>> {
                let v = v?;
                Ok(match v {
                    Value::Array(a) => a
                        .get(&Key::from_bytes(b"x_hook".to_vec()))
                        .map(|x| String::from_utf8_lossy(&x.to_string_bytes()).into_owned()),
                    _ => None,
                })
            };

            let post_row = wprs_query::cache::get_post(ctx, 9201)
                .map_err(|e| format!("{e:?}"))?
                .ok_or("missing seeded post 9201")?;
            let r_post = tag_of(posts::prepare_post(ctx, &post_row, &[b"post".to_vec()]));
            let r_page = tag_of(posts::prepare_page(ctx, &post_row));
            let r_media = tag_of(posts::prepare_media_item(ctx, None, b"thumbnail"));
            let pt_obj = wprs_rest::post_type_object(ctx, "post")
                .map_err(|e| format!("{e:?}"))?
                .ok_or("missing post type")?;
            let r_pt = tag_of(types::prepare_post_type(ctx, "post", pt_obj, &[]));
            let tax_obj = wprs_rest::taxonomy_object(ctx, "category")
                .map_err(|e| format!("{e:?}"))?
                .ok_or("missing category taxonomy")?;
            let r_tax = tag_of(types::prepare_taxonomy(ctx, "category", tax_obj, &[]));
            let mut fake_term = PhpArray::new();
            fake_term.insert(Key::from_bytes(b"term_id".to_vec()), Value::Int(1));
            fake_term.insert(Key::from_bytes(b"term_group".to_vec()), Value::Int(0));
            fake_term.insert(Key::from_bytes(b"term_taxonomy_id".to_vec()), Value::Int(1));
            fake_term.insert(Key::from_bytes(b"parent".to_vec()), Value::Int(0));
            fake_term.insert(Key::from_bytes(b"count".to_vec()), Value::Int(1));
            let r_term = tag_of(terms::prepare_term(ctx, &Value::Array(fake_term)));
            let r_user = tag_of(users::prepare_user(ctx, 1, &PhpArray::new()));
            let fake_comment: wprs_query::Row = vec![
                ("comment_ID".into(), Some(b"1".to_vec())),
                ("comment_post_ID".into(), Some(b"9201".to_vec())),
                ("comment_author".into(), Some(b"Tester".to_vec())),
                (
                    "comment_author_email".into(),
                    Some(b"t@example.com".to_vec()),
                ),
                ("comment_author_url".into(), Some(b"".to_vec())),
                ("comment_author_IP".into(), Some(b"127.0.0.1".to_vec())),
                ("comment_date".into(), Some(b"2024-04-01 00:00:00".to_vec())),
                (
                    "comment_date_gmt".into(),
                    Some(b"2024-04-01 00:00:00".to_vec()),
                ),
                ("comment_content".into(), Some(b"hi".to_vec())),
                ("comment_approved".into(), Some(b"1".to_vec())),
                ("comment_parent".into(), Some(b"0".to_vec())),
                ("user_id".into(), Some(b"0".to_vec())),
                ("comment_type".into(), Some(b"comment".to_vec())),
            ];
            let r_comment = tag_of(comments::prepare_comment(ctx, &fake_comment));

            for hook in [
                "xmlrpc_prepare_post",
                "xmlrpc_prepare_page",
                "xmlrpc_prepare_media_item",
                "xmlrpc_prepare_post_type",
                "xmlrpc_prepare_taxonomy",
                "xmlrpc_prepare_term",
                "xmlrpc_prepare_user",
                "xmlrpc_prepare_comment",
            ] {
                ctx.hooks.remove(hook, "wprs_xh_test", 10);
            }

            Ok(serde_json::json!({
                "post": r_post?,
                "page": r_page?,
                "media": r_media?,
                "post_type": r_pt?,
                "taxonomy": r_tax?,
                "term": r_term?,
                "user": r_user?,
                "comment": r_comment?,
            }))
        }
        "xmlrpc_insert_and_publish" => {
            let published_ids = Arc::new(Mutex::new(Vec::<i64>::new()));
            let pub_ref = Arc::clone(&published_ids);
            ctx.hooks.add(
                "xmlrpc_wp_insert_post_data",
                "wprs_xh_ipd",
                10,
                wprs_hooks::Callback {
                    function: Arc::new(|_, a| {
                        let mut pd = match a.first() {
                            Some(Value::Array(m)) => m.clone(),
                            _ => PhpArray::new(),
                        };
                        pd.insert(
                            Key::from_bytes(b"post_title".to_vec()),
                            Value::String(b"Filtered XMLRPC Title".to_vec()),
                        );
                        Value::Array(pd)
                    }),
                    accepted_args: 2,
                },
            );
            ctx.hooks.add(
                "xmlrpc_publish_post",
                "wprs_xh_pp",
                10,
                wprs_hooks::Callback {
                    function: Arc::new(move |_, a| {
                        if let Some(id) = a.first().map(Value::to_int)
                            && let Ok(mut g) = pub_ref.lock()
                        {
                            g.push(id);
                        }
                        Value::Null
                    }),
                    accepted_args: 1,
                },
            );
            let prev_user = ctx.current_user;
            ctx.current_user = 1;
            let mut post_data = PhpArray::new();
            post_data.insert(
                Key::from_bytes(b"post_type".to_vec()),
                Value::String(b"post".to_vec()),
            );
            post_data.insert(
                Key::from_bytes(b"post_status".to_vec()),
                Value::String(b"publish".to_vec()),
            );
            post_data.insert(
                Key::from_bytes(b"post_title".to_vec()),
                Value::String(b"Original Title".to_vec()),
            );
            post_data.insert(
                Key::from_bytes(b"post_content".to_vec()),
                Value::String(b"Body".to_vec()),
            );
            post_data.insert(Key::from_bytes(b"post_author".to_vec()), Value::Int(1));
            let outcome = posts::insert_post_for_test(ctx, 1, &post_data);
            ctx.current_user = prev_user;
            ctx.hooks
                .remove("xmlrpc_wp_insert_post_data", "wprs_xh_ipd", 10);
            ctx.hooks.remove("xmlrpc_publish_post", "wprs_xh_pp", 10);

            let saved_id = match outcome {
                ixr_server::CallOutcome::Value(v) => v.to_int(),
                ixr_server::CallOutcome::Fault(e) => {
                    return Err(format!("insert_post fault {}: {:?}", e.code, e.message));
                }
                ixr_server::CallOutcome::Unsupported(e) => return Err(e),
            };
            let title = wprs_query::cache::get_post(ctx, saved_id)
                .map_err(|e| format!("{e:?}"))?
                .and_then(|r| {
                    r.into_iter()
                        .find(|(k, _)| k == "post_title")
                        .and_then(|(_, v)| v)
                })
                .map(|b| String::from_utf8_lossy(&b).into_owned())
                .unwrap_or_default();
            // Clean up created post so DB remains pristine (including term relationships and counts).
            let _ = wprs_rest::wp_delete_post(ctx, saved_id, true);
            wprs_query::cache::clean_post_cache(ctx, &[saved_id]);
            let fired = published_ids
                .lock()
                .map(|v| v.contains(&saved_id))
                .unwrap_or(false);
            Ok(serde_json::json!({"title": title, "publish_hook_fired": fired}))
        }
        "magic_call" => {
            let srv = server::WpXmlrpcServer::new(ctx)?;
            let res = match srv.magic_call(sc["name"].as_str().unwrap_or("unknown")) {
                ixr_server::CallOutcome::Value(Value::Bool(b)) => serde_json::json!(b),
                _ => serde_json::Value::Null,
            };
            Ok(res)
        }
        "log_io" => {
            let dep_calls = Arc::new(Mutex::new(Vec::<Vec<String>>::new()));
            let dref = Arc::clone(&dep_calls);
            ctx.hooks.add(
                "deprecated_function_run",
                "wprs_xh_dep",
                10,
                wprs_hooks::Callback {
                    function: Arc::new(move |_, a| {
                        let row: Vec<String> = a
                            .iter()
                            .take(3)
                            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                            .collect();
                        if let Ok(mut g) = dref.lock() {
                            g.push(row);
                        }
                        Value::Null
                    }),
                    accepted_args: 3,
                },
            );
            let line = log_io(ctx, b"I", b"payload", false);
            ctx.hooks
                .remove("deprecated_function_run", "wprs_xh_dep", 10);
            let calls = dep_calls.lock().unwrap_or_else(|e| e.into_inner()).clone();
            Ok(serde_json::json!({
                "logged": line.is_some(),
                "deprecated": calls,
            }))
        }
        "entry_hooks" => {
            let rsd_fired = Arc::new(Mutex::new(0i64));
            let rref = Arc::clone(&rsd_fired);
            ctx.hooks.add(
                "xmlrpc_rsd_apis",
                "wprs_xh_rsd",
                10,
                wprs_hooks::Callback {
                    function: Arc::new(move |_, _| {
                        if let Ok(mut g) = rref.lock() {
                            *g += 1;
                        }
                        Value::Null
                    }),
                    accepted_args: 0,
                },
            );
            let rsd_resp = rsd(ctx)?;
            ctx.hooks.remove("xmlrpc_rsd_apis", "wprs_xh_rsd", 10);

            let seen_class = Arc::new(Mutex::new(String::new()));
            let cref = Arc::clone(&seen_class);
            ctx.hooks.add(
                "wp_xmlrpc_server_class",
                "wprs_xh_cls",
                10,
                wprs_hooks::Callback {
                    function: Arc::new(move |_, a| {
                        let s = a
                            .first()
                            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                            .unwrap_or_default();
                        if let Ok(mut g) = cref.lock() {
                            *g = s;
                        }
                        a.first().cloned().unwrap_or(Value::Null)
                    }),
                    accepted_args: 1,
                },
            );
            let prev_method = std::mem::replace(&mut ctx.method, "GET".to_owned());
            let _ = serve(ctx, "");
            ctx.method = prev_method;
            ctx.hooks
                .remove("wp_xmlrpc_server_class", "wprs_xh_cls", 10);

            ctx.hooks.add(
                "wp_die_xmlrpc_handler",
                "wprs_xh_die",
                10,
                wprs_hooks::Callback {
                    function: Arc::new(|_, a| {
                        let orig = a
                            .first()
                            .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                            .unwrap_or_default();
                        Value::String(format!("{orig}:custom").into_bytes())
                    }),
                    accepted_args: 1,
                },
            );
            let die_handler =
                String::from_utf8_lossy(&wp_die_xmlrpc_handler(ctx).to_string_bytes()).into_owned();
            ctx.hooks.remove("wp_die_xmlrpc_handler", "wprs_xh_die", 10);

            Ok(serde_json::json!({
                "rsd_status": rsd_resp.status,
                "rsd_fired": *rsd_fired.lock().unwrap_or_else(|e| e.into_inner()),
                "seen_class": seen_class.lock().unwrap_or_else(|e| e.into_inner()).clone(),
                "die_handler": die_handler,
            }))
        }
        other => Err(format!("unknown xmlrpc_hooks op: {other}")),
    }
}
