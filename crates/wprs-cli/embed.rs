//! `wp embed` (wp-cli/embed-command, WP-CLI 2.11.0):
//! `embed cache clear|find|trigger`, `embed fetch`, `embed handler list`,
//! `embed provider list|match`.

use super::format::{Formatter, arg_string, json_encode, truthy};
use super::{Arg, Assoc, Cli, Command, Halt, Param, unsupported};
use crate::embed_helpers::{HandlerCallback, WpEmbed, wp_embed_defaults, wp_maybe_load_embeds};
use std::sync::Arc;
use wprs_formatting::query_arg::wp_parse_args;
use wprs_hooks::{Callback, HookContext, apply_filters};
use wprs_http_client::oembed::{OEmbedArgs, WpOEmbed, oembed_data_to_php};
use wprs_model::meta::{self, MetaType};
use wprs_php::pcre::preg_quote;
use wprs_php::{Key, PhpArray, Value};
use wprs_query::QueryContext;

const LIST_FORMAT: Param = Param {
    name: "format",
    desc: "Render output in a particular format.",
    options: &["table", "csv", "json"],
    default: Some("table"),
};

pub(super) static COMMANDS: &[Command] = &[
    Command {
        path: "embed cache",
        alias: None,
        synopsis: "<command>",
        params: &[],
        run: None,
    },
    Command {
        path: "embed cache clear",
        alias: None,
        synopsis: "<post_id>",
        params: &[],
        run: Some(cache_clear),
    },
    Command {
        path: "embed cache find",
        alias: None,
        synopsis: "<url> [--width=<width>] [--height=<height>] [--discover]",
        params: &[],
        run: Some(cache_find),
    },
    Command {
        path: "embed cache trigger",
        alias: None,
        synopsis: "<post_id>",
        params: &[],
        run: Some(cache_trigger),
    },
    Command {
        path: "embed fetch",
        alias: None,
        synopsis: "<url> [--width=<width>] [--height=<height>] [--post-id=<id>] [--discover] [--skip-cache] [--skip-sanitization] [--do-shortcode] [--limit-response-size=<size>] [--raw] [--raw-format=<json|xml>]",
        params: &[Param {
            name: "raw-format",
            desc: "Render raw oEmbed data in a particular format. Defaults to json. Can only be specified in conjunction with the 'raw' option.",
            options: &["json", "xml"],
            default: None,
        }],
        run: Some(fetch),
    },
    Command {
        path: "embed handler",
        alias: None,
        synopsis: "<command>",
        params: &[],
        run: None,
    },
    Command {
        path: "embed handler list",
        alias: None,
        synopsis: "[--field=<field>] [--fields=<fields>] [--format=<format>]",
        params: &[LIST_FORMAT],
        run: Some(handler_list),
    },
    Command {
        path: "embed provider",
        alias: None,
        synopsis: "<command>",
        params: &[],
        run: None,
    },
    Command {
        path: "embed provider list",
        alias: None,
        synopsis: "[--field=<field>] [--fields=<fields>] [--format=<format>] [--force-regex]",
        params: &[LIST_FORMAT],
        run: Some(provider_list),
    },
    Command {
        path: "embed provider match",
        alias: None,
        synopsis: "<url> [--discover] [--limit-response-size=<size>] [--link-type=<json|xml>]",
        params: &[Param {
            name: "link-type",
            desc: "Whether to accept only a certain link type when using discovery. Defaults to any (json or xml), preferring json. Not compatible with 'no-discover'.",
            options: &["json", "xml"],
            default: None,
        }],
        run: Some(provider_match),
    },
];

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn s(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

fn arg_value(arg: &Arg) -> Value {
    match arg {
        Arg::Str(v) => Value::String(v.as_bytes().to_vec()),
        Arg::Bool(b) => Value::Bool(*b),
    }
}

fn flag(assoc: &Assoc, name: &str) -> bool {
    assoc.get(name).is_some_and(|a| truthy(&arg_string(a)))
}

fn callback_name(cb: &HandlerCallback) -> Vec<u8> {
    match cb {
        HandlerCallback::Audio => b"wp_embed_handler_audio".to_vec(),
        HandlerCallback::Video => b"wp_embed_handler_video".to_vec(),
        HandlerCallback::YouTube => b"wp_embed_handler_youtube".to_vec(),
        HandlerCallback::Named(name) => name.clone(),
        HandlerCallback::ReturnFalse
        | HandlerCallback::ReturnHtml(_)
        | HandlerCallback::ReturnMatch(_)
        | HandlerCallback::NotCallable => Vec::new(),
    }
}

fn loaded_embed(cli: &mut Cli) -> WpEmbed {
    let mut embed = WpEmbed::new();
    wp_maybe_load_embeds(&mut cli.ctx, &mut embed);
    embed
}

fn wildcard_to_regex(matchmask: &str) -> String {
    let with_token = matchmask.replace('*', "___wildcard___");
    let quoted =
        String::from_utf8_lossy(&preg_quote(with_token.as_bytes(), Some(b'#'))).into_owned();
    let re = format!("#{}#i", quoted.replace("___wildcard___", "(.+)"));
    if let Some(rest) = re.strip_prefix("#http\\://") {
        format!("#https?\\://{rest}")
    } else {
        re
    }
}

/// `WP_CLI\Embeds\Handler_Command::list_handlers`.
fn handler_list(cli: &mut Cli, _args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let embed = loaded_embed(cli);
    let mut items = Vec::new();
    for (&priority, handlers) in &embed.handlers {
        for handler in handlers {
            let mut item = PhpArray::new();
            item.insert(key("id"), Value::String(handler.id.clone()));
            item.insert(key("regex"), Value::String(handler.regex.clone()));
            item.insert(
                key("callback"),
                Value::String(callback_name(&handler.callback)),
            );
            item.insert(key("priority"), Value::Int(priority));
            items.push(item);
        }
    }
    Formatter::new(assoc, &["id", "regex"]).display_items(cli, items)
}

/// `WP_CLI\Embeds\Provider_Command::list_providers`.
fn provider_list(cli: &mut Cli, _args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let oembed = WpOEmbed::new(&mut cli.ctx);
    let force_regex = flag(assoc, "force-regex");
    let mut items = Vec::with_capacity(oembed.providers.len());
    for entry in oembed.providers {
        let format = if force_regex && !entry.is_regex {
            wildcard_to_regex(&entry.match_mask)
        } else {
            entry.match_mask
        };
        let mut item = PhpArray::new();
        item.insert(key("format"), s(&format));
        item.insert(key("endpoint"), s(&entry.endpoint));
        item.insert(key("regex"), s(if entry.is_regex { "1" } else { "0" }));
        items.push(item);
    }
    Formatter::new(assoc, &["format", "endpoint"]).display_items(cli, items)
}

/// `WP_CLI\Embeds\Provider_Command::match_provider`.
fn provider_match(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let url = &args[0];
    let discover = assoc.get("discover").is_none_or(|a| truthy(&arg_string(a)));
    let limit_opt = assoc.get("limit-response-size");
    let link_type_opt = assoc.get("link-type");

    if !discover && (limit_opt.is_some() || link_type_opt.is_some()) {
        let msg = if limit_opt.is_some() && link_type_opt.is_some() {
            "The 'limit-response-size' and 'link-type' options can only be used with discovery."
        } else if limit_opt.is_some() {
            "The 'limit-response-size' option can only be used with discovery."
        } else {
            "The 'link-type' option can only be used with discovery."
        };
        return Err(cli.error(msg));
    }

    let limit_hook = limit_opt
        .map(arg_string)
        .filter(|v| truthy(v))
        .map(|limit| {
            let limit_val = Value::String(limit.into_bytes());
            cli.ctx.hooks().add(
                "oembed_remote_get_args",
                "wprs_cli_embed_limit",
                10,
                Callback {
                    accepted_args: 1,
                    function: Arc::new(move |_, hook_args| {
                        let mut arr = match hook_args.first() {
                            Some(Value::Array(a)) => a.clone(),
                            _ => PhpArray::new(),
                        };
                        arr.insert(key("limit_response_size"), limit_val.clone());
                        Value::Array(arr)
                    }),
                },
            );
        });

    let link_type_hook = link_type_opt
        .map(arg_string)
        .filter(|v| truthy(v))
        .map(|wanted| {
            cli.ctx.hooks().add(
                "oembed_linktypes",
                "wprs_cli_embed_link_type",
                10,
                Callback {
                    accepted_args: 1,
                    function: Arc::new(move |_, hook_args| {
                        let mut out = PhpArray::new();
                        if let Some(Value::Array(a)) = hook_args.first() {
                            for (k, v) in a.iter() {
                                if String::from_utf8_lossy(&v.to_string_bytes()) == wanted {
                                    out.insert(k.clone(), v.clone());
                                }
                            }
                        }
                        Value::Array(out)
                    }),
                },
            );
        });

    let oembed = WpOEmbed::new(&mut cli.ctx);
    let provider = oembed.get_provider(&mut cli.ctx, url, discover);

    if limit_hook.is_some() {
        cli.ctx
            .hooks()
            .remove("oembed_remote_get_args", "wprs_cli_embed_limit", 10);
    }
    if link_type_hook.is_some() {
        cli.ctx
            .hooks()
            .remove("oembed_linktypes", "wprs_cli_embed_link_type", 10);
    }

    let Some(provider) = provider else {
        let msg = if !discover {
            "No oEmbed provider found for given URL. Maybe try discovery?"
        } else {
            "No oEmbed provider found for given URL."
        };
        return Err(cli.error(msg));
    };
    cli.line(provider.as_bytes());
    Ok(())
}

/// `WP_CLI\Embeds\Cache_Command::clear`.
fn cache_clear(cli: &mut Cli, args: &[String], _assoc: &Assoc) -> Result<(), Halt> {
    let post_id = Value::String(args[0].as_bytes().to_vec()).to_int().abs();
    let oembed_keys = post_oembed_meta_keys(cli, post_id)?;
    if oembed_keys.is_empty() {
        return Err(cli.error("No cache to clear!"));
    }
    for meta_key in oembed_keys {
        meta::delete(&mut cli.ctx, MetaType::Post, post_id as u64, &meta_key)
            .map_err(|e| super::error(&format!("wprs: could not delete oEmbed meta: {e}")))?;
    }
    cli.success("Cleared oEmbed cache.");
    Ok(())
}

fn post_oembed_meta_keys(cli: &mut Cli, post_id: i64) -> Result<Vec<Vec<u8>>, Halt> {
    if post_id <= 0 {
        return Ok(Vec::new());
    }
    let prefix = cli.ctx.table_prefix();
    let rows = cli
        .ctx
        .query_rows(&format!(
            "SELECT meta_key FROM {prefix}postmeta WHERE post_id = {post_id} ORDER BY meta_id ASC"
        ))
        .map_err(|e| super::error(&format!("wprs: could not read postmeta: {e}")))?;
    let mut keys: Vec<Vec<u8>> = Vec::new();
    for row in rows {
        let Some(meta_key) = row
            .into_iter()
            .find(|(n, _)| n == "meta_key")
            .and_then(|(_, v)| v)
        else {
            continue;
        };
        if meta_key.starts_with(b"_oembed_") && !keys.contains(&meta_key) {
            keys.push(meta_key);
        }
    }
    Ok(keys)
}

/// `WP_CLI\Embeds\Cache_Command::find`.
fn cache_find(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let url = &args[0];
    let mut oembed_args = PhpArray::new();
    if let Some(width) = assoc.get("width") {
        oembed_args.insert(key("width"), arg_value(width));
    }
    if let Some(height) = assoc.get("height") {
        oembed_args.insert(key("height"), arg_value(height));
    }
    let discovers: Vec<Option<&'static str>> = match assoc.get("discover") {
        Some(d) => vec![Some(if truthy(&arg_string(d)) { "1" } else { "0" })],
        None => vec![None, Some("1"), Some("0")],
    };

    let defaults = wp_embed_defaults(&mut cli.ctx, url.as_bytes(), &Value::Null);
    let mut attr = wp_parse_args(
        &mut cli.ctx,
        &Value::Array(oembed_args),
        &Value::Array(defaults),
    );
    let embed = WpEmbed::new();

    for discover in discovers {
        if let Some(d) = discover {
            attr.insert(key("discover"), s(d));
        }
        let serialized = wprs_php::php_serialize(&Value::Array(attr.clone())).unwrap_or_default();
        let mut md5_input = url.as_bytes().to_vec();
        md5_input.extend_from_slice(&serialized);
        let key_suffix = wprs_php::functions::md5_hex(&md5_input);
        if let Some(cached_post_id) = embed.find_oembed_post_id(&mut cli.ctx, &key_suffix) {
            cli.line(cached_post_id.to_string().as_bytes());
            return Ok(());
        }
    }

    Err(cli.error("No cache post ID found!"))
}

/// `WP_CLI\Embeds\Cache_Command::trigger`.
fn cache_trigger(cli: &mut Cli, args: &[String], _assoc: &Assoc) -> Result<(), Halt> {
    let post_id_str = &args[0];
    let Some(post) = super::post::fetch(cli, post_id_str)? else {
        cli.warning(&format!("Post id '{post_id_str}' not found."));
        return Ok(());
    };
    let post_id = Value::String(wprs_feeds::content::field(&post, "ID")).to_int();
    if post_id == 0 {
        cli.warning(&format!("Post id '{post_id_str}' not found."));
        return Ok(());
    }
    let post_type =
        String::from_utf8_lossy(&wprs_feeds::content::field(&post, "post_type")).into_owned();

    let mut default_types = PhpArray::new();
    for pt in ["post", "page", "attachment", "wp_block", "wp_navigation"] {
        default_types.insert(key(pt), s(pt));
    }
    let allowed_types = apply_filters(
        &mut cli.ctx,
        "embed_cache_oembed_types",
        Value::Array(default_types),
        &[],
    );
    let allowed = match allowed_types {
        Value::Array(arr) => arr
            .iter()
            .any(|(_, v)| String::from_utf8_lossy(&v.to_string_bytes()) == post_type),
        _ => false,
    };
    if !allowed {
        cli.warning(&format!(
            "Cannot cache oEmbed results for '{post_type}' post type"
        ));
        return Ok(());
    }

    let mut embed = loaded_embed(cli);
    embed.cache_oembed(&mut cli.ctx, post_id, &Value::Null);
    cli.success("Caching triggered!");
    Ok(())
}

/// `WP_CLI\Embeds\Fetch_Command::__invoke`.
fn fetch(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let url = &args[0];
    let raw = flag(assoc, "raw");
    let raw_format_opt = assoc.get("raw-format");
    let post_id_opt = assoc.get("post-id");
    let discover_opt = assoc.get("discover");
    let limit_opt = assoc.get("limit-response-size");
    let width_opt = assoc.get("width");
    let height_opt = assoc.get("height");

    let mut oembed_args = PhpArray::new();
    if let Some(width) = width_opt {
        oembed_args.insert(key("width"), arg_value(width));
    }
    if let Some(height) = height_opt {
        oembed_args.insert(key("height"), arg_value(height));
    }
    if let Some(d) = discover_opt {
        oembed_args.insert(
            key("discover"),
            s(if truthy(&arg_string(d)) { "1" } else { "0" }),
        );
    }

    let discover = discover_opt.is_none_or(|a| truthy(&arg_string(a)));

    if !discover && limit_opt.is_some() {
        return Err(cli.error("The 'limit-response-size' option can only be used with discovery."));
    }
    if !raw && raw_format_opt.is_some() {
        return Err(cli.error("The 'raw-format' option can only be used with the 'raw' option."));
    }

    let limit_hook = limit_opt
        .map(arg_string)
        .filter(|v| truthy(v))
        .map(|limit| {
            let limit_val = Value::String(limit.into_bytes());
            cli.ctx.hooks().add(
                "oembed_remote_get_args",
                "wprs_cli_embed_fetch_limit",
                i64::MAX,
                Callback {
                    accepted_args: 1,
                    function: Arc::new(move |_, hook_args| {
                        let mut arr = match hook_args.first() {
                            Some(Value::Array(a)) => a.clone(),
                            _ => PhpArray::new(),
                        };
                        arr.insert(key("limit_response_size"), limit_val.clone());
                        Value::Array(arr)
                    }),
                },
            );
        });

    let result = if raw {
        fetch_raw(cli, url, &oembed_args, discover, raw_format_opt)
    } else {
        fetch_html(cli, url, oembed_args, discover, post_id_opt, assoc)
    };

    if limit_hook.is_some() {
        cli.ctx.hooks().remove(
            "oembed_remote_get_args",
            "wprs_cli_embed_fetch_limit",
            i64::MAX,
        );
    }

    result
}

fn fetch_raw(
    cli: &mut Cli,
    url: &str,
    oembed_args: &PhpArray,
    discover: bool,
    raw_format_opt: Option<&Arg>,
) -> Result<(), Halt> {
    let width = oembed_args.get(&key("width")).map(Value::to_int);
    let height = oembed_args.get(&key("height")).map(Value::to_int);
    let req_args = OEmbedArgs {
        width,
        height,
        discover,
    };

    let local_data = wprs_rest::oembed::get_oembed_response_data_for_url(
        &mut cli.ctx,
        url.as_bytes(),
        width.unwrap_or(0),
    )
    .map_err(|e| match e {
        wprs_rest::RestError::Unsupported(what) => unsupported(what),
        _ => super::error("wprs: could not resolve local oEmbed data."),
    })?;

    let data_val = if let Some(arr) = local_data {
        Value::Array(arr)
    } else {
        let oembed = WpOEmbed::new(&mut cli.ctx);
        let Some(provider) = oembed.get_provider(&mut cli.ctx, url, discover) else {
            let msg = if !discover {
                "No oEmbed provider found for given URL. Maybe try discovery?"
            } else {
                "No oEmbed provider found for given URL."
            };
            return Err(cli.error(msg));
        };
        let Some(data) = oembed.fetch(&mut cli.ctx, &provider, url, &req_args) else {
            return Err(cli.error("There was an error fetching the oEmbed data."));
        };
        oembed_data_to_php(&data)
    };

    if raw_format_opt.map(arg_string).as_deref() == Some("xml") {
        let xml = wprs_rest::oembed::oembed_create_xml(&mut cli.ctx, &data_val)
            .map_err(|e| match e {
                wprs_rest::RestError::Unsupported(what) => unsupported(what),
                _ => super::error("wprs: could not create oEmbed XML."),
            })?
            .unwrap_or_default();
        cli.log(&xml);
    } else {
        let json = json_encode(&data_val)?;
        cli.log(&json);
    }
    Ok(())
}

fn fetch_html(
    cli: &mut Cli,
    url: &str,
    oembed_args: PhpArray,
    discover: bool,
    post_id_opt: Option<&Arg>,
    assoc: &Assoc,
) -> Result<(), Halt> {
    let mut embed = loaded_embed(cli);
    let prev_post = cli.ctx.feed.post.take();

    if let Some(pid_arg) = post_id_opt {
        let pid_str = arg_string(pid_arg);
        if truthy(&pid_str) {
            match super::post::fetch(cli, &pid_str)? {
                Some(row) => {
                    let id = Value::String(wprs_feeds::content::field(&row, "ID")).to_int();
                    embed.post_id = Some(id);
                    cli.ctx.feed.post = Some(row);
                }
                None => {
                    cli.warning(&format!("Post id '{pid_str}' not found."));
                }
            }
        }
    }

    let skip_cache = flag(assoc, "skip-cache");
    if skip_cache {
        embed.usecache = false;
        cli.ctx.hooks().add(
            "oembed_ttl",
            "wprs_cli_embed_zero_ttl",
            i64::MAX,
            Callback {
                accepted_args: 1,
                function: Arc::new(|_, _| Value::Int(0)),
            },
        );
    } else {
        embed.usecache = true;
    }

    cli.ctx.hooks().add(
        "embed_oembed_discover",
        "wprs_cli_embed_discover",
        i64::MAX,
        Callback {
            accepted_args: 1,
            function: Arc::new(move |_, _| Value::Bool(discover)),
        },
    );

    let html_val = embed.shortcode(
        &mut cli.ctx,
        &Value::Array(oembed_args),
        url.as_bytes(),
        &Value::Null,
    );

    cli.ctx
        .hooks()
        .remove("embed_oembed_discover", "wprs_cli_embed_discover", i64::MAX);
    if skip_cache {
        cli.ctx
            .hooks()
            .remove("oembed_ttl", "wprs_cli_embed_zero_ttl", i64::MAX);
    }

    let result = if html_val == Value::Bool(false) {
        Err(cli.error("There was an error fetching the oEmbed data."))
    } else {
        let mut html = html_val.to_string_bytes();
        if html.first() == Some(&b'[') && flag(assoc, "do-shortcode") {
            html = wprs_feeds::content::shortcodes::do_shortcode(&mut cli.ctx, &html, true)
                .map_err(|e| match e {
                    wprs_feeds::FeedError::Unsupported(what) => unsupported(what),
                    other => super::error(&format!("wprs: shortcode failed: {other:?}")),
                })?;
        }
        cli.log(&html);
        Ok(())
    };

    cli.ctx.feed.post = prev_post;
    result
}
