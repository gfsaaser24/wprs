//! `wp site` (wp-cli/entity-command Site_Command, WP-CLI 2.11.0).
//!
//! Single site only: the multisite leaves, `site meta`, `site option` and
//! `site switch-language` stay `run: None` so `wp site` usage is exact.
//! `site empty --uploads` refuses after the confirmation: wprs has no
//! wp_upload_dir() here, and its uploads base is inside the install.

use super::format::{arg_string, truthy};
use super::multisite::{
    META_GET_FORMAT, META_LIST_FORMAT, META_LIST_ORDER, META_LIST_ORDERBY, META_WRITE_FORMAT,
    not_multisite,
};
use super::{Assoc, Cli, Command, Halt, Param, unsupported};
use wprs_php::{PhpArray, Value};
use wprs_query::QueryContext;

const SITE_GENERATE_FORMAT: Param = Param {
    name: "format",
    desc: "Render output in a particular format.",
    options: &["progress", "ids"],
    default: Some("progress"),
};

const SITE_LIST_FORMAT: Param = Param {
    name: "format",
    desc: "Render output in a particular format.",
    options: &["table", "csv", "count", "ids", "json", "yaml"],
    default: Some("table"),
};

const SITE_OPTION_LIST_FORMAT: Param = Param {
    name: "format",
    desc: "Render output in a particular format.",
    options: &["table", "json", "csv", "count", "yaml", "total_bytes"],
    default: Some("table"),
};

/// A leaf wprs has not ported: listed so `wp site` usage stays exact.
const fn later(path: &'static str, synopsis: &'static str) -> Command {
    Command {
        path,
        alias: None,
        synopsis,
        params: &[],
        run: None,
    }
}

pub(super) static COMMANDS: &[Command] = &[
    Command {
        path: "site activate",
        alias: None,
        synopsis: "[<id>...] [--slug=<slug>]",
        params: &[],
        run: Some(site_activate),
    },
    Command {
        path: "site archive",
        alias: None,
        synopsis: "[<id>...] [--slug=<slug>]",
        params: &[],
        run: Some(site_archive),
    },
    Command {
        path: "site create",
        alias: None,
        synopsis: "--slug=<slug> [--title=<title>] [--email=<email>] [--network_id=<network-id>] [--private] [--porcelain]",
        params: &[],
        run: Some(site_create),
    },
    Command {
        path: "site deactivate",
        alias: None,
        synopsis: "[<id>...] [--slug=<slug>]",
        params: &[],
        run: Some(site_deactivate),
    },
    Command {
        path: "site delete",
        alias: None,
        synopsis: "[<site-id>] [--slug=<slug>] [--yes] [--keep-tables]",
        params: &[],
        run: Some(site_delete),
    },
    Command {
        path: "site empty",
        alias: None,
        synopsis: "[--uploads] [--yes]",
        params: &[],
        run: Some(empty),
    },
    Command {
        path: "site generate",
        alias: None,
        synopsis: "[--count=<number>] [--slug=<slug>] [--email=<email>] [--network_id=<network-id>] [--private] [--format=<format>]",
        params: &[SITE_GENERATE_FORMAT],
        run: Some(not_multisite),
    },
    Command {
        path: "site list",
        alias: None,
        synopsis: "[--network=<id>] [--<field>=<value>] [--site__in=<value>] [--site_user=<value>] [--field=<field>] [--fields=<fields>] [--format=<format>]",
        params: &[SITE_LIST_FORMAT],
        run: Some(site_list),
    },
    Command {
        path: "site mature",
        alias: None,
        synopsis: "[<id>...] [--slug=<slug>]",
        params: &[],
        run: Some(site_mature),
    },
    later("site meta", "<command>"),
    Command {
        path: "site meta add",
        alias: None,
        synopsis: "<id> <key> [<value>] [--format=<format>]",
        params: &[META_WRITE_FORMAT],
        run: Some(not_multisite),
    },
    Command {
        path: "site meta delete",
        alias: None,
        synopsis: "<id> [<key>] [<value>] [--all]",
        params: &[],
        run: Some(not_multisite),
    },
    Command {
        path: "site meta get",
        alias: None,
        synopsis: "<id> <key> [--format=<format>]",
        params: &[META_GET_FORMAT],
        run: Some(not_multisite),
    },
    Command {
        path: "site meta list",
        alias: None,
        synopsis: "<id> [--keys=<keys>] [--fields=<fields>] [--format=<format>] [--orderby=<fields>] [--order=<order>] [--unserialize]",
        params: &[META_LIST_FORMAT, META_LIST_ORDERBY, META_LIST_ORDER],
        run: Some(not_multisite),
    },
    Command {
        path: "site meta patch",
        alias: None,
        synopsis: "<action> <id> <key> <key-path>... [<value>] [--format=<format>]",
        params: &[META_WRITE_FORMAT],
        run: Some(not_multisite),
    },
    Command {
        path: "site meta pluck",
        alias: None,
        synopsis: "<id> <key> <key-path>... [--format=<format>]",
        params: &[],
        run: Some(not_multisite),
    },
    Command {
        path: "site meta update",
        alias: None,
        synopsis: "<id> <key> [<value>] [--format=<format>]",
        params: &[META_WRITE_FORMAT],
        run: Some(not_multisite),
    },
    later("site option", "<command>"),
    Command {
        path: "site option add",
        alias: None,
        synopsis: "<key> [<value>] [--format=<format>]",
        params: &[META_WRITE_FORMAT],
        run: Some(not_multisite),
    },
    Command {
        path: "site option delete",
        alias: None,
        synopsis: "<key>",
        params: &[],
        run: Some(not_multisite),
    },
    Command {
        path: "site option get",
        alias: None,
        synopsis: "<key> [--format=<format>]",
        params: &[META_GET_FORMAT],
        run: Some(not_multisite),
    },
    Command {
        path: "site option list",
        alias: None,
        synopsis: "[--search=<pattern>] [--site_id=<id>] [--field=<field>] [--fields=<fields>] [--format=<format>]",
        params: &[SITE_OPTION_LIST_FORMAT],
        run: Some(not_multisite),
    },
    Command {
        path: "site option patch",
        alias: None,
        synopsis: "<action> <key> <key-path>... [<value>] [--format=<format>]",
        params: &[META_WRITE_FORMAT],
        run: Some(not_multisite),
    },
    Command {
        path: "site option pluck",
        alias: None,
        synopsis: "<key> <key-path>... [--format=<format>]",
        params: &[],
        run: Some(not_multisite),
    },
    Command {
        path: "site option update",
        alias: None,
        synopsis: "<key> [<value>] [--format=<format>]",
        params: &[META_WRITE_FORMAT],
        run: Some(not_multisite),
    },
    Command {
        path: "site private",
        alias: None,
        synopsis: "[<id>...] [--slug=<slug>]",
        params: &[],
        run: Some(site_private),
    },
    Command {
        path: "site public",
        alias: None,
        synopsis: "[<id>...] [--slug=<slug>]",
        params: &[],
        run: Some(site_public),
    },
    Command {
        path: "site spam",
        alias: None,
        synopsis: "[<id>...] [--slug=<slug>]",
        params: &[],
        run: Some(site_spam),
    },
    Command {
        path: "site switch-language",
        alias: None,
        synopsis: "<language>",
        params: &[],
        run: Some(super::language::site_switch_language),
    },
    Command {
        path: "site unarchive",
        alias: None,
        synopsis: "[<id>...] [--slug=<slug>]",
        params: &[],
        run: Some(site_unarchive),
    },
    Command {
        path: "site unmature",
        alias: None,
        synopsis: "[<id>...] [--slug=<slug>]",
        params: &[],
        run: Some(site_unmature),
    },
    Command {
        path: "site unspam",
        alias: None,
        synopsis: "[<id>...] [--slug=<slug>]",
        params: &[],
        run: Some(site_unspam),
    },
];

fn site_activate(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    update_site_status_field(cli, args, assoc, "deleted", 0, "activated")
}
fn site_deactivate(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    update_site_status_field(cli, args, assoc, "deleted", 1, "deactivated")
}
fn site_archive(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    update_site_status_field(cli, args, assoc, "archived", 1, "archived")
}
fn site_unarchive(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    update_site_status_field(cli, args, assoc, "archived", 0, "unarchived")
}
fn site_spam(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    update_site_status_field(cli, args, assoc, "spam", 1, "marked as spam")
}
fn site_unspam(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    update_site_status_field(cli, args, assoc, "spam", 0, "removed from spam")
}
fn site_public(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    update_site_status_field(cli, args, assoc, "public", 1, "marked as public")
}
fn site_private(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    update_site_status_field(cli, args, assoc, "public", 0, "marked as private")
}
fn site_mature(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    update_site_status_field(cli, args, assoc, "mature", 1, "marked as mature")
}
fn site_unmature(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    update_site_status_field(cli, args, assoc, "mature", 0, "marked as unmature")
}

/// `Site_Command::get_sites_ids` + `update_site_status`.
fn update_site_status_field(
    cli: &mut Cli,
    args: &[String],
    assoc: &Assoc,
    field: &str,
    value: i64,
    verb: &str,
) -> Result<(), Halt> {
    if !cli.ctx.is_multisite {
        if assoc.get("slug").is_some() {
            return Err(unsupported("`wp site <status> --slug` on single-site"));
        }
        if args.is_empty() {
            return Err(cli.error(
                "Please specify one or more IDs of sites, or pass the slug for a single site using --slug.",
            ));
        }
        let id = Value::String(args[0].as_bytes().to_vec()).to_int();
        return Err(cli.error(&format!("Could not find the site with ID {id}.")));
    }
    let mut ids: Vec<i64> = Vec::new();
    if let Some(slug_val) = assoc.get("slug") {
        let slug = arg_string(slug_val);
        let site = crate::admin::multisite_ops::get_site_by_slug(&mut cli.ctx, &slug)
            .map_err(|e| cli.error(&e))?
            .ok_or_else(|| cli.error(&format!("Could not find site with slug '{slug}'.")))?;
        ids.push(site.blog_id);
    } else if args.is_empty() {
        return Err(cli.error(
            "Please specify one or more IDs of sites, or pass the slug for a single site using --slug.",
        ));
    } else {
        for raw in args {
            let id = Value::String(raw.as_bytes().to_vec()).to_int();
            if crate::admin::multisite_ops::get_site_record(&mut cli.ctx, id)
                .map_err(|e| cli.error(&e))?
                .is_none()
            {
                return Err(cli.error(&format!("Could not find the site with ID {id}.")));
            }
            ids.push(id);
        }
    }
    for id in ids {
        crate::admin::multisite_ops::update_site_status(&mut cli.ctx, id, field, value)
            .map_err(|e| cli.error(&e))?;
        cli.success(&format!("Site {id} {verb}."));
    }
    Ok(())
}

/// `Site_Command::create` (`wp site create`).
fn site_create(cli: &mut Cli, _args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    if !cli.ctx.is_multisite {
        return not_multisite(cli, _args, assoc);
    }
    let raw_slug = assoc.get("slug").map(arg_string).unwrap_or_default();
    let slug = crate::admin::multisite_ops::sanitize_site_slug(&raw_slug);
    if slug.is_empty() {
        return Err(cli.error("Missing or invalid --slug parameter."));
    }
    let title = assoc
        .get("title")
        .map(arg_string)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| slug.clone());
    let network_id = assoc
        .get("network_id")
        .map(arg_string)
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(cli.ctx.network_id.max(1));
    let public = !flag_set(assoc, "private");
    let porcelain = flag_set(assoc, "porcelain");

    let base_domain = crate::admin::multisite_ops::current_network_domain(&mut cli.ctx);
    let base_path = crate::admin::multisite_ops::current_network_path(&mut cli.ctx);
    let scheme = crate::admin::multisite_ops::network_scheme(&mut cli.ctx);
    let (domain, path) = if cli.ctx.subdomain_install {
        (format!("{slug}.{base_domain}"), "/".to_string())
    } else {
        (
            base_domain,
            format!("{}{slug}/", base_path.trim_end_matches('/')),
        )
    };

    let email = assoc
        .get("email")
        .map(arg_string)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            wprs_options::site::get(&mut cli.ctx, "admin_email", Value::Bool(false))
                .ok()
                .and_then(|v| match v {
                    Value::String(b) => Some(String::from_utf8_lossy(&b).into_owned()),
                    _ => None,
                })
                .unwrap_or_else(|| "admin@example.com".to_string())
        });

    // Resolve user by email (or fall back to admin user 1).
    let base = cli.ctx.base_prefix();
    let escaped_email = String::from_utf8_lossy(&wprs_db::esc_sql(email.as_bytes())).into_owned();
    let user_id = cli
        .ctx
        .query_rows(&format!(
            "SELECT ID FROM `{base}users` WHERE user_email = '{escaped_email}' LIMIT 1"
        ))
        .ok()
        .and_then(|rows| {
            rows.first()
                .and_then(|r| r.iter().find(|(k, _)| k.eq_ignore_ascii_case("ID")))
                .and_then(|(_, v)| v.as_deref())
                .and_then(|b| std::str::from_utf8(b).ok())
                .and_then(|s| s.parse::<u64>().ok())
        })
        .unwrap_or(1);

    let blog_id = crate::admin::multisite_ops::create_site(
        &mut cli.ctx,
        &crate::admin::multisite_ops::CreateSiteArgs {
            domain: domain.clone(),
            path: path.clone(),
            title,
            user_id,
            network_id,
            public,
            scheme: scheme.clone(),
            default_theme: "twentytwentyfive".to_string(),
            admin_email: email,
        },
    )
    .map_err(|e| cli.error(&e))?;

    if porcelain {
        cli.line(blog_id.to_string().as_bytes());
    } else {
        let url = format!("{scheme}://{domain}{path}");
        cli.success(&format!("Site {blog_id} created: {url}"));
    }
    Ok(())
}

/// `Site_Command::delete` (`wp site delete`).
fn site_delete(cli: &mut Cli, args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    if !cli.ctx.is_multisite {
        return not_multisite(cli, args, assoc);
    }
    let site = if let Some(slug_val) = assoc.get("slug") {
        let slug = arg_string(slug_val);
        crate::admin::multisite_ops::get_site_by_slug(&mut cli.ctx, &slug)
            .map_err(|e| cli.error(&e))?
            .ok_or_else(|| cli.error(&format!("Could not find site with slug '{slug}'.")))?
    } else if let Some(raw_id) = args.first() {
        let id = Value::String(raw_id.as_bytes().to_vec()).to_int();
        crate::admin::multisite_ops::get_site_record(&mut cli.ctx, id)
            .map_err(|e| cli.error(&e))?
            .ok_or_else(|| cli.error(&format!("Could not find the site with ID {id}.")))?
    } else {
        return Err(cli.error("Please specify a site ID or --slug=<slug>."));
    };
    let scheme = crate::admin::multisite_ops::network_scheme(&mut cli.ctx);
    let url = site.url(&scheme);
    if !flag_set(assoc, "yes") {
        super::confirm(&format!(
            "Are you sure you want to delete the '{url}' site?"
        ))?;
    }
    let drop_tables = !flag_set(assoc, "keep-tables");
    crate::admin::multisite_ops::delete_site(&mut cli.ctx, site.blog_id, drop_tables)
        .map_err(|e| cli.error(&e))?;
    cli.success(&format!("The site at '{url}' was deleted."));
    Ok(())
}

/// `Site_Command::list_` (`wp site list`).
fn site_list(cli: &mut Cli, _args: &[String], assoc: &Assoc) -> Result<(), Halt> {
    if !cli.ctx.is_multisite {
        return not_multisite(cli, _args, assoc);
    }
    let network_id = assoc
        .get("network")
        .map(arg_string)
        .and_then(|s| s.parse::<i64>().ok());
    let sites = crate::admin::multisite_ops::list_sites(&mut cli.ctx, network_id)
        .map_err(|e| cli.error(&e))?;
    let scheme = crate::admin::multisite_ops::network_scheme(&mut cli.ctx);
    let format = assoc
        .get("format")
        .map(arg_string)
        .unwrap_or_else(|| "table".to_string());
    if format == "count" {
        cli.line(sites.len().to_string().as_bytes());
        return Ok(());
    }
    if format == "ids" {
        let line = sites
            .iter()
            .map(|s| s.blog_id.to_string())
            .collect::<Vec<_>>()
            .join(" ");
        cli.line(line.as_bytes());
        return Ok(());
    }
    let fields: Vec<String> = if let Some(f) = assoc.get("field").map(arg_string) {
        vec![f]
    } else if let Some(fs) = assoc.get("fields").map(arg_string) {
        fs.split(',').map(|s| s.trim().to_string()).collect()
    } else {
        vec![
            "blog_id".into(),
            "url".into(),
            "last_updated".into(),
            "registered".into(),
        ]
    };
    let mut items: Vec<PhpArray> = Vec::with_capacity(sites.len());
    for s in &sites {
        let mut arr = PhpArray::new();
        let ins = |a: &mut PhpArray, k: &str, v: String| {
            a.insert(
                wprs_php::Key::from_bytes(k.as_bytes().to_vec()),
                Value::String(v.into_bytes()),
            );
        };
        ins(&mut arr, "blog_id", s.blog_id.to_string());
        ins(&mut arr, "site_id", s.site_id.to_string());
        ins(&mut arr, "domain", s.domain.clone());
        ins(&mut arr, "path", s.path.clone());
        ins(&mut arr, "url", s.url(&scheme));
        ins(&mut arr, "registered", s.registered.clone());
        ins(&mut arr, "last_updated", s.last_updated.clone());
        ins(&mut arr, "public", s.public.to_string());
        ins(&mut arr, "archived", s.archived.to_string());
        ins(&mut arr, "mature", s.mature.to_string());
        ins(&mut arr, "spam", s.spam.to_string());
        ins(&mut arr, "deleted", s.deleted.to_string());
        ins(&mut arr, "lang_id", s.lang_id.to_string());
        items.push(arr);
    }
    if format == "json" {
        let json_items: Vec<serde_json::Value> = items
            .iter()
            .map(|item| {
                let mut map = serde_json::Map::new();
                for f in &fields {
                    let v = item
                        .get(&wprs_php::Key::from_bytes(f.as_bytes().to_vec()))
                        .map(|v| String::from_utf8_lossy(&v.to_string_bytes()).into_owned())
                        .unwrap_or_default();
                    map.insert(f.clone(), serde_json::Value::String(v));
                }
                serde_json::Value::Object(map)
            })
            .collect();
        let text = serde_json::to_string(&json_items).unwrap_or_else(|_| "[]".to_string());
        cli.line(text.as_bytes());
        return Ok(());
    }
    if assoc.get("field").is_some() {
        for item in &items {
            let v = item
                .get(&wprs_php::Key::from_bytes(fields[0].as_bytes().to_vec()))
                .map(|v| v.to_string_bytes())
                .unwrap_or_default();
            cli.line(&v);
        }
        return Ok(());
    }
    super::format::show_table(cli, &items, &fields)
}

fn flag_set(assoc: &Assoc, key: &str) -> bool {
    assoc.get(key).is_some_and(|v| truthy(&arg_string(v)))
}

fn option_error(error: wprs_options::OptionError) -> Halt {
    match error {
        wprs_options::OptionError::Unsupported(part) => unsupported(part),
        other => super::error(&format!("wprs: {other}")),
    }
}

/// `{$wpdb->$name}`.
fn table(cli: &Cli, name: &str) -> Result<String, Halt> {
    cli.ctx
        .database
        .table(name)
        .map_err(|_| unsupported(format_args!("the {name} table name")))
}

/// `$wpdb->query( $sql )`.
fn query(cli: &mut Cli, sql: &str) -> Result<(), Halt> {
    let database = cli.ctx.database.clone();
    database
        .execute(&mut cli.ctx.connection, sql)
        .map(|_| ())
        .map_err(|e| super::error(&format!("wprs: the site empty query failed: {e}")))
}

/// `$wpdb->insert( $wpdb->$name, $fields )`.
fn insert(cli: &mut Cli, name: &str, fields: &[(&str, wprs_db::Field)]) -> Result<(), Halt> {
    let database = cli.ctx.database.clone();
    database
        .insert_row(&mut cli.ctx.connection, name, fields)
        .map(|_| ())
        .map_err(|e| super::error(&format!("wprs: the site empty insert failed: {e}")))
}

fn truncate(cli: &mut Cli, name: &str) -> Result<(), Halt> {
    let table = table(cli, name)?;
    query(cli, &format!("TRUNCATE TABLE {table}"))
}

/// Site_Command::empty_.
fn empty(cli: &mut Cli, _: &[String], assoc: &Assoc) -> Result<(), Halt> {
    let uploads = flag_set(assoc, "uploads");
    let upload_message = if uploads {
        ", and delete its uploads directory"
    } else {
        ""
    };
    let url = crate::login::site_url(&mut cli.ctx, "", None)
        .map_err(|e| unsupported(format_args!("site_url here ({e})")))?;
    let url = String::from_utf8_lossy(&url).into_owned();
    if !flag_set(assoc, "yes") {
        super::confirm(&format!(
            "Are you sure you want to empty the site at '{url}' of all posts, links, comments, and terms{upload_message}?"
        ))?;
    }

    // empty_posts(): object cache deletes only, then truncation.
    truncate(cli, "posts")?;
    truncate(cli, "postmeta")?;

    // empty_links(): wp_delete_object_term_relationships() per link only
    // touches the term tables that empty_taxonomies() truncates below.
    truncate(cli, "links")?;

    // empty_comments().
    truncate(cli, "comments")?;
    truncate(cli, "commentmeta")?;

    // empty_taxonomies(): delete_option( "{$taxonomy}_children" ) once per
    // taxonomy, in first-seen order.
    let term_taxonomy = table(cli, "term_taxonomy")?;
    let rows = cli
        .ctx
        .query_rows(&format!("SELECT term_id, taxonomy FROM {term_taxonomy}"))
        .map_err(|e| super::error(&format!("wprs: could not read the terms: {e}")))?;
    let mut taxonomies: Vec<Vec<u8>> = Vec::new();
    for row in &rows {
        let taxonomy = super::post::row_text(row, "taxonomy").to_vec();
        if !taxonomies.contains(&taxonomy) {
            taxonomies.push(taxonomy);
        }
    }
    for taxonomy in taxonomies {
        let name = format!("{}_children", String::from_utf8_lossy(&taxonomy));
        wprs_options::delete(&mut cli.ctx, &name).map_err(option_error)?;
    }
    truncate(cli, "terms")?;
    truncate(cli, "term_taxonomy")?;
    truncate(cli, "term_relationships")?;
    truncate(cli, "termmeta")?;

    // insert_default_terms(): global_terms_enabled() is false on a single
    // site, so the category is term 1.
    use wprs_db::Field;
    insert(
        cli,
        "terms",
        &[
            ("term_id", Field::Int(1)),
            ("name", Field::text("Uncategorized")),
            ("slug", Field::text("uncategorized")),
            ("term_group", Field::Int(0)),
        ],
    )?;
    insert(
        cli,
        "term_taxonomy",
        &[
            ("term_id", Field::Int(1)),
            ("taxonomy", Field::text("category")),
            ("description", Field::text("")),
            ("parent", Field::Int(0)),
            ("count", Field::Int(0)),
        ],
    )?;

    // reset_options().
    wprs_options::update(
        &mut cli.ctx,
        "wp_page_for_privacy_policy",
        Value::Int(0),
        &Value::Null,
    )
    .map_err(option_error)?;
    wprs_options::update(
        &mut cli.ctx,
        "sticky_posts",
        Value::Array(PhpArray::new()),
        &Value::Null,
    )
    .map_err(option_error)?;

    if uploads {
        let _ = crate::login::INSTALL_ROOT.set(cli.root.clone());
        let upload_dir = wprs_rest::media_writes::upload_dir(&mut cli.ctx, None)
            .map_err(super::term::rest_error)?;
        empty_uploads_dir(&upload_dir.basedir)?;
    }

    cli.success(&format!("The site at '{url}' was emptied."));
    Ok(())
}

/// Remove files and subdirectories inside `basedir`, preserving `/sites/` on
/// the main site, matching Site_Command::empty_() with `--uploads`.
fn empty_uploads_dir(basedir: &std::path::Path) -> Result<(), Halt> {
    if !basedir.is_dir() {
        return Ok(());
    }
    let mut files = Vec::new();
    let mut dirs = Vec::new();
    let mut stack = vec![basedir.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let entries = std::fs::read_dir(&dir)
            .map_err(|e| super::error(&format!("wprs: could not read {}: {e}", dir.display())))?;
        for entry in entries.flatten() {
            let path = entry.path();
            let real = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
            // Don't clobber subsites when operating on the main site.
            if real
                .to_string_lossy()
                .to_ascii_lowercase()
                .contains("/sites/")
            {
                continue;
            }
            if path.is_dir() && !path.is_symlink() {
                dirs.push(real);
                stack.push(path);
            } else {
                files.push(real);
            }
        }
    }
    for file in files {
        let _ = std::fs::remove_file(file);
    }
    // Remove deepest directories first.
    dirs.sort_by_key(|p| std::cmp::Reverse(p.components().count()));
    for dir in dirs {
        let _ = std::fs::remove_dir(dir);
    }
    let _ = std::fs::remove_dir(basedir);
    Ok(())
}
