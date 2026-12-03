//! WP_REST_Users_Controller view-context reads for a logged-out request with
//! default collection parameters, and link-template.php::get_avatar_data.
use crate::url::{add_query_arg, rawurlencode, rest_url};
use crate::{
    Links, Matched, Outcome, RestContext, RestError, RestErrorResponse, RestResponse, add_link,
    assoc, for_collection, list, require_unhooked, string_of, text, unsupported,
};
use wprs_hooks::apply_filters;
use wprs_php::{Key, PhpArray, Value};
use wprs_query::Row;
use wprs_query::wp_query::post_field;

/// get_post_types(['show_in_rest' => true], 'names') for the core registrations.
pub(crate) const REST_POST_TYPES: &[&str] = &[
    "post",
    "page",
    "attachment",
    "nav_menu_item",
    "wp_block",
    "wp_template",
    "wp_template_part",
    "wp_global_styles",
    "wp_navigation",
    "wp_font_family",
    "wp_font_face",
];

fn field(row: &Row, name: &str) -> Vec<u8> {
    post_field(row, name).unwrap_or_default().to_vec()
}
fn id_of(row: &Row) -> i64 {
    Value::String(field(row, "ID")).to_int()
}

/// count_user_posts($id, REST post types) for a logged-out viewer
/// (get_posts_by_author_sql with only published posts).
fn count_user_posts<C: RestContext>(ctx: &mut C, user_id: i64) -> Result<i64, RestError> {
    let prefix = ctx.table_prefix();
    // get_posts_by_author_sql($types, true, $user_id, false).
    require_unhooked(ctx, "pub_priv_sql_capability")?;
    let viewer = wprs_auth::capabilities::CapabilityContext::current_user_id(ctx);
    let mut clauses = Vec::new();
    for t in REST_POST_TYPES {
        let Some(caps) = wprs_auth::capabilities::post_type(t.as_bytes()) else {
            continue;
        };
        let read_private = caps.get("read_private_posts").ok_or_else(|| {
            RestError::Unsupported("post types without read_private_posts".into())
        })?;
        let mut status = String::from("post_status = 'publish'");
        // Private posts count with read_private_posts, or for the author.
        if crate::can(ctx, read_private.as_bytes(), &[])?
            || (viewer != 0 && viewer as i64 == user_id)
        {
            status.push_str(" OR post_status = 'private'");
        }
        clauses.push(format!("( post_type = '{t}' AND ( {status} ) )"));
    }
    let clauses = clauses.join(" OR ");
    let count = ctx.query_column(&format!(
        "SELECT COUNT(*) FROM {prefix}posts WHERE ( {clauses} ) AND post_author = {user_id}"
    ))?;
    let count = count
        .first()
        .map_or(0, |c| Value::String(c.clone()).to_int());
    let types = list(REST_POST_TYPES.iter().map(|t| text(t.as_bytes())).collect());
    Ok(apply_filters(
        ctx,
        "get_usernumposts",
        Value::Int(count),
        &[Value::Int(user_id), types, Value::Bool(false)],
    )
    .to_int())
}

/// WP_REST_Users_Controller::get_item_permissions_check.
pub(crate) fn get_item_permission<C: RestContext>(
    ctx: &mut C,
    matched: &Matched,
    q: &crate::params::Query,
) -> Result<Result<(), RestErrorResponse>, RestError> {
    let invalid = RestErrorResponse {
        code: "rest_user_invalid_id",
        message: "Invalid user ID.",
        status: 404,
    };
    let id = Value::String(matched.param("id").unwrap_or_default().to_vec()).to_int();
    if id <= 0 {
        return Ok(Err(invalid));
    }
    let prefix = ctx.table_prefix();
    if ctx
        .query_column(&format!(
            "SELECT ID FROM {prefix}users WHERE ID = {id} LIMIT 1"
        ))?
        .is_empty()
    {
        return Ok(Err(invalid));
    }
    let viewer = wprs_auth::capabilities::CapabilityContext::current_user_id(ctx);
    if viewer == 0 && ctx.block_rest_user_enum() {
        return Ok(Err(RestErrorResponse {
            code: "rest_user_cannot_view",
            message: "Sorry, you are not allowed to list users.",
            status: crate::auth_required_code(ctx),
        }));
    }
    if viewer != 0 && viewer as i64 == id {
        return Ok(Ok(()));
    }
    if q.edit && !crate::can(ctx, b"edit_user", &[Value::Int(id)])? {
        return Ok(Err(RestErrorResponse {
            code: "rest_forbidden_context",
            message: "Sorry, you are not allowed to edit this user.",
            status: crate::auth_required_code(ctx),
        }));
    }
    if viewer != 0
        && (crate::can(ctx, b"edit_user", &[Value::Int(id)])?
            || crate::can(ctx, b"list_users", &[])?)
    {
        return Ok(Ok(()));
    }
    if count_user_posts(ctx, id)? == 0 {
        return Ok(Err(RestErrorResponse {
            code: "rest_user_cannot_view",
            message: "Sorry, you are not allowed to list users.",
            status: crate::auth_required_code(ctx),
        }));
    }
    Ok(Ok(()))
}

/// link-template.php::get_avatar_data(...)['url'] for a WP_User.
fn avatar_url<C: RestContext>(ctx: &mut C, email: &[u8], size: i64) -> Result<Vec<u8>, RestError> {
    for name in ["pre_get_avatar_data", "get_avatar_data", "get_avatar_url"] {
        require_unhooked(ctx, name)?;
    }
    let size = if size > 0 { size } else { 96 };
    let mut default = wprs_options::get(ctx, "avatar_default", Some(text(b"mystery")))?;
    if !default.to_bool() {
        default = wprs_options::get(ctx, "avatar_default", Some(text(b"mystery")))?;
    }
    let default: Option<Vec<u8>> = match string_of(default, "avatar_default")?.as_slice() {
        b"mm" | b"mystery" | b"mysteryman" => Some(b"mm".to_vec()),
        b"gravatar_default" => None,
        b"initials" => return unsupported("initials avatars"),
        other => Some(other.to_vec()),
    };
    let rating = match wprs_options::get(ctx, "avatar_rating", None)? {
        Value::String(s) => s.to_ascii_lowercase(),
        Value::Bool(false) | Value::Null => Vec::new(),
        _ => return unsupported("non-string avatar_rating"),
    };
    let trimmed = {
        let ws = |c: &u8| matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0 | 0x0b);
        let start = email.iter().position(|c| !ws(c)).unwrap_or(email.len());
        let end = email.iter().rposition(|c| !ws(c)).map_or(start, |e| e + 1);
        email[start..end].to_ascii_lowercase()
    };
    let hash = if email.is_empty() {
        String::new()
    } else {
        use sha2::Digest;
        sha2::Sha256::digest(&trimmed)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    };
    // array_filter drops falsy values ('0' and '' included), then rawurlencode_deep.
    let mut args: Vec<(Vec<u8>, Value)> = vec![(b"s".to_vec(), text(size.to_string().as_bytes()))];
    if let Some(d) = default.filter(|d| !d.is_empty() && d != b"0") {
        args.push((b"d".to_vec(), text(&rawurlencode(&d))));
    }
    if !rating.is_empty() && rating != b"0" {
        args.push((b"r".to_vec(), text(&rawurlencode(&rating))));
    }
    let base = format!("https://secure.gravatar.com/avatar/{hash}");
    add_query_arg(ctx, &args, base.as_bytes())
}

/// rest_get_avatar_urls.
/// rest_get_avatar_urls for the email address get_avatar_data resolves.
pub(crate) fn avatar_urls<C: RestContext>(ctx: &mut C, email: &[u8]) -> Result<Value, RestError> {
    require_unhooked(ctx, "rest_avatar_sizes")?;
    let mut urls = PhpArray::new();
    for size in [24, 48, 96] {
        let url = avatar_url(ctx, email, size)?;
        urls.insert(Key::Int(size), text(&url));
    }
    Ok(Value::Array(urls))
}

/// author-template.php::get_author_posts_url on plain permalinks.
fn author_posts_url<C: RestContext>(
    ctx: &mut C,
    id: i64,
    nicename: &[u8],
) -> Result<Vec<u8>, RestError> {
    if wprs_options::get(ctx, "permalink_structure", None)?.to_bool() {
        return Ok(wprs_feeds::permalinks::get_author_posts_url(
            ctx, id, nicename,
        )?);
    }
    let home = wprs_feeds::links::home_url(ctx, b"/", Value::Null)?;
    let link = [home.as_slice(), format!("?author={id}").as_bytes()].concat();
    string_of(
        apply_filters(
            ctx,
            "author_link",
            text(&link),
            &[Value::Int(id), text(nicename)],
        ),
        "author_link",
    )
}

/// The user's single `description` meta value (WP_User::__get).
fn description<C: RestContext>(ctx: &mut C, id: i64) -> Result<Vec<u8>, RestError> {
    require_unhooked(ctx, "get_user_metadata")?;
    let prefix = ctx.table_prefix();
    let rows = ctx.query_column(&format!(
        "SELECT meta_value FROM {prefix}usermeta WHERE user_id = {id} AND meta_key = 'description' ORDER BY umeta_id ASC LIMIT 1"
    ))?;
    Ok(rows.into_iter().next().unwrap_or_default())
}

/// WP_REST_Users_Controller::prepare_item_for_response in view context.
fn prepare_item<C: RestContext>(ctx: &mut C, user: &Row) -> Result<RestResponse, RestError> {
    require_unhooked(ctx, "rest_prepare_user")?;
    let id = id_of(user);
    let nicename = field(user, "user_nicename");
    let data = assoc(vec![
        ("id", Value::Int(id)),
        ("name", text(&field(user, "display_name"))),
        ("url", text(&field(user, "user_url"))),
        ("description", text(&description(ctx, id)?)),
        ("link", text(&author_posts_url(ctx, id, &nicename)?)),
        ("slug", text(&nicename)),
        ("avatar_urls", avatar_urls(ctx, &field(user, "user_email"))?),
        // The only registered user meta (wp_persisted_preferences) is edit-context.
        ("meta", list(Vec::new())),
    ]);
    let mut response = RestResponse::new(data);
    let mut links = Links::new();
    let self_url = rest_url(ctx, format!("wp/v2/users/{id}").as_bytes())?;
    add_link(&mut links, "self", self_url, Vec::new());
    let collection = rest_url(ctx, b"wp/v2/users")?;
    add_link(&mut links, "collection", collection, Vec::new());
    response.links = links;
    Ok(response)
}

/// WP_REST_Users_Controller::get_items with default parameters.
/// WP_REST_Users_Controller::get_items_permissions_check.
pub(crate) fn get_items_permission<C: RestContext>(
    ctx: &mut C,
    q: &crate::params::Query,
) -> Result<Result<(), RestErrorResponse>, RestError> {
    let code = crate::auth_required_code(ctx);
    if ctx.block_rest_user_enum()
        && wprs_auth::capabilities::CapabilityContext::current_user_id(ctx) == 0
    {
        return Ok(Err(RestErrorResponse {
            code: "rest_user_cannot_view",
            message: "Sorry, you are not allowed to list users.",
            status: code,
        }));
    }
    for (param, message) in [
        (
            "roles",
            "Sorry, you are not allowed to filter users by role.",
        ),
        (
            "capabilities",
            "Sorry, you are not allowed to filter users by capability.",
        ),
    ] {
        if q.list(param).is_some_and(|l| !l.is_empty()) && !crate::can(ctx, b"list_users", &[])? {
            return Ok(Err(RestErrorResponse {
                code: "rest_user_cannot_view",
                message,
                status: code,
            }));
        }
    }
    if q.edit && !crate::can(ctx, b"list_users", &[])? {
        return Ok(Err(RestErrorResponse {
            code: "rest_forbidden_context",
            message: "Sorry, you are not allowed to edit users.",
            status: code,
        }));
    }
    if matches!(q.string("orderby"), Some(b"email" | b"registered_date"))
        && !crate::can(ctx, b"list_users", &[])?
    {
        return Ok(Err(RestErrorResponse {
            code: "rest_forbidden_orderby",
            message: "Sorry, you are not allowed to order users by this parameter.",
            status: code,
        }));
    }
    if q.string("who") == Some(b"authors") {
        // A REST post type supporting authors whose edit_posts cap the user has.
        for cap in [
            b"edit_posts".as_slice(),
            b"edit_pages",
            b"edit_theme_options",
        ] {
            if crate::can(ctx, cap, &[])? {
                return Ok(Ok(()));
            }
        }
        return Ok(Err(RestErrorResponse {
            code: "rest_forbidden_who",
            message: "Sorry, you are not allowed to query users by this parameter.",
            status: code,
        }));
    }
    Ok(Ok(()))
}

/// WP_REST_Users_Controller::get_items: the request mapped to WP_User_Query
/// arguments, then each user prepared for the response.
pub(crate) fn get_items<C: RestContext>(ctx: &mut C, q: &crate::params::Query) -> Outcome {
    require_unhooked(ctx, "rest_user_query")?;
    let raw = |name: &str| {
        q.raw
            .get(&Key::from_bytes(name.as_bytes().to_vec()))
            .cloned()
    };
    let strings =
        |items: &[Vec<u8>]| list(items.iter().map(|i| Value::String(i.clone())).collect());
    let ints = |items: &[i64]| list(items.iter().map(|i| Value::Int(*i)).collect());
    let mut args = PhpArray::new();
    let set = |args: &mut PhpArray, name: &str, value: Value| {
        args.insert(Key::from_bytes(name.as_bytes().to_vec()), value);
    };
    // Registered parameters present in the request (defaults included).
    set(
        &mut args,
        "exclude",
        ints(q.ints("exclude").unwrap_or_default()),
    );
    set(
        &mut args,
        "include",
        ints(q.ints("include").unwrap_or_default()),
    );
    let order = q.string("order").unwrap_or(b"asc").to_vec();
    set(&mut args, "order", Value::String(order));
    let per_page = q.per_page;
    set(&mut args, "number", Value::Int(per_page));
    if raw("search").is_some() {
        set(
            &mut args,
            "search",
            Value::String(q.string("search").unwrap_or_default().to_vec()),
        );
    }
    if let Some(roles) = q.list("roles") {
        set(&mut args, "role__in", strings(roles));
    }
    if let Some(caps) = q.list("capabilities") {
        set(&mut args, "capability__in", strings(caps));
    }
    if let Some(slugs) = q.list("slug") {
        set(&mut args, "nicename__in", strings(slugs));
    }
    let offset = match q.ints("offset") {
        Some([offset]) if *offset != 0 => *offset,
        _ => (q.page - 1) * per_page,
    };
    set(&mut args, "offset", Value::Int(offset));
    let orderby = match q.string("orderby").unwrap_or(b"name") {
        b"id" => "ID",
        b"include" => "include",
        b"name" => "display_name",
        b"registered_date" => "registered",
        b"slug" => "user_nicename",
        b"include_slugs" => "nicename__in",
        b"email" => "user_email",
        _ => "user_url",
    };
    set(&mut args, "orderby", text(orderby.as_bytes()));
    let list_users = crate::can(ctx, b"list_users", &[])?;
    let rest_types = || list(REST_POST_TYPES.iter().map(|t| text(t.as_bytes())).collect());
    if q.string("who") == Some(b"authors") {
        set(&mut args, "who", text(b"authors"));
    } else if !list_users {
        set(&mut args, "has_published_posts", rest_types());
    }
    match raw("has_published_posts") {
        Some(Value::Bool(true)) => set(&mut args, "has_published_posts", rest_types()),
        Some(Value::Array(types)) if !types.is_empty() => {
            set(&mut args, "has_published_posts", Value::Array(types))
        }
        _ => {}
    }
    let search = q.string("search").unwrap_or_default();
    if !search.is_empty() && search != b"0" {
        let valid: &[&str] = if list_users {
            &[
                "ID",
                "user_login",
                "user_nicename",
                "user_email",
                "display_name",
            ]
        } else {
            &["ID", "user_login", "user_nicename", "display_name"]
        };
        if !list_users {
            set(&mut args, "search_columns", strings_of(valid));
        }
        let requested: Vec<&str> = q
            .list("search_columns")
            .unwrap_or_default()
            .iter()
            .filter_map(|column| match column.as_slice() {
                b"id" => Some("ID"),
                b"username" => Some("user_login"),
                b"slug" => Some("user_nicename"),
                b"email" => Some("user_email"),
                b"name" => Some("display_name"),
                _ => None,
            })
            .filter(|column| valid.contains(column))
            .collect();
        if !requested.is_empty() {
            set(&mut args, "search_columns", strings_of(&requested));
        }
        let wrapped = [b"*".as_slice(), search, b"*"].concat();
        set(&mut args, "search", Value::String(wrapped));
    }
    let result = wprs_query::user_query::query(ctx, &args)?;
    let prefix = ctx.table_prefix();
    let mut items = Vec::new();
    if !result.ids.is_empty() {
        let joined = result
            .ids
            .iter()
            .map(i64::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let rows = ctx.query_rows(&format!(
            "SELECT * FROM {prefix}users WHERE ID IN ({joined})"
        ))?;
        for id in &result.ids {
            let Some(row) = rows.iter().find(|r| id_of(r) == *id) else {
                continue;
            };
            if q.edit && !crate::can(ctx, b"edit_user", &[Value::Int(*id)])? {
                continue;
            }
            let mut response = if q.edit {
                prepare_item_edit(ctx, row)?
            } else {
                prepare_item(ctx, row)?
            };
            if q.embed {
                response.data = crate::embed_view(response.data, EMBED);
            }
            items.push(for_collection(ctx, response)?);
        }
    }
    // A zero total re-counts without paging, which yields the same zero.
    let total = result.total;
    let mut response = RestResponse::new(list(items));
    response.header("X-WP-Total", total.to_string(), true);
    let max_pages = (total + per_page - 1) / per_page;
    response.header("X-WP-TotalPages", max_pages.to_string(), true);
    let page = (offset as f64 / per_page as f64 + 1.0).ceil() as i64;
    crate::pagination_links(ctx, &mut response, q, b"wp/v2/users", page, max_pages)?;
    Ok(Ok(response))
}

fn strings_of(items: &[&str]) -> Value {
    list(items.iter().map(|i| text(i.as_bytes())).collect())
}

/// WP_REST_Users_Controller::get_user: Some(id) when the user exists.
pub(crate) fn user_exists<C: RestContext>(ctx: &mut C, id: i64) -> Result<bool, RestError> {
    if id <= 0 {
        return Ok(false);
    }
    let prefix = ctx.table_prefix();
    Ok(!ctx
        .query_column(&format!(
            "SELECT ID FROM {prefix}users WHERE ID = {id} LIMIT 1"
        ))?
        .is_empty())
}

/// update_item_permissions_check / delete_item_permissions_check (no roles).
pub(crate) fn write_permission<C: RestContext>(
    ctx: &mut C,
    id: i64,
    delete: bool,
) -> Result<Result<(), RestErrorResponse>, RestError> {
    if !user_exists(ctx, id)? {
        return Ok(Err(RestErrorResponse {
            code: "rest_user_invalid_id",
            message: "Invalid user ID.",
            status: 404,
        }));
    }
    let (cap, code, message): (&[u8], _, _) = if delete {
        (
            b"delete_user",
            "rest_user_cannot_delete",
            "Sorry, you are not allowed to delete this user.",
        )
    } else {
        (
            b"edit_user",
            "rest_cannot_edit",
            "Sorry, you are not allowed to edit this user.",
        )
    };
    if crate::can(ctx, cap, &[Value::Int(id)])? {
        Ok(Ok(()))
    } else {
        Ok(Err(RestErrorResponse {
            code,
            message,
            status: crate::auth_required_code(ctx),
        }))
    }
}

/// WP_REST_Users_Controller::get_current_item.
pub(crate) fn get_current_item<C: RestContext>(ctx: &mut C, q: &crate::params::Query) -> Outcome {
    let id = wprs_auth::capabilities::CapabilityContext::current_user_id(ctx);
    if id == 0 {
        return Ok(Err(RestErrorResponse {
            code: "rest_not_logged_in",
            message: "You are not currently logged in.",
            status: 401,
        }));
    }
    let prefix = ctx.table_prefix();
    let Some(user) = ctx
        .query_rows(&format!(
            "SELECT * FROM {prefix}users WHERE ID = {id} LIMIT 1"
        ))?
        .into_iter()
        .next()
    else {
        return crate::unsupported("a current user without a users row");
    };
    let mut response = if q.edit {
        prepare_item_edit(ctx, &user)?
    } else {
        prepare_item(ctx, &user)?
    };
    if q.embed {
        response.data = crate::embed_view(response.data, EMBED);
    }
    Ok(Ok(response))
}

/// WP_REST_Users_Controller::get_item (permission already checked).
/// Fields the users controller keeps in the embed context.
const EMBED: &[(&str, &[&str])] = &[
    ("id", &[]),
    ("name", &[]),
    ("url", &[]),
    ("description", &[]),
    ("link", &[]),
    ("slug", &[]),
    ("avatar_urls", &[]),
];

pub(crate) fn get_item<C: RestContext>(
    ctx: &mut C,
    matched: &Matched,
    q: &crate::params::Query,
) -> Outcome {
    let id = Value::String(matched.param("id").unwrap_or_default().to_vec()).to_int();
    let prefix = ctx.table_prefix();
    let Some(user) = ctx
        .query_rows(&format!(
            "SELECT * FROM {prefix}users WHERE ID = {id} LIMIT 1"
        ))?
        .into_iter()
        .next()
    else {
        return Ok(Err(RestErrorResponse {
            code: "rest_user_invalid_id",
            message: "Invalid user ID.",
            status: 404,
        }));
    };
    let mut response = if q.edit {
        prepare_item_edit(ctx, &user)?
    } else {
        prepare_item(ctx, &user)?
    };
    if q.embed {
        response.data = crate::embed_view(response.data, EMBED);
    }
    Ok(Ok(response))
}

/// A user's single meta value (get_user_meta( $id, $key, true )).
fn user_meta<C: RestContext>(
    ctx: &mut C,
    id: i64,
    key: &str,
) -> Result<Option<Vec<u8>>, RestError> {
    require_unhooked(ctx, "get_user_metadata")?;
    let prefix = ctx.table_prefix();
    let rows = ctx.query_column(&format!(
        "SELECT meta_value FROM {prefix}usermeta WHERE user_id = {id} AND meta_key = '{key}' ORDER BY umeta_id ASC LIMIT 1"
    ))?;
    Ok(rows.into_iter().next())
}

fn object_of(properties: PhpArray) -> Value {
    Value::Object {
        class: "stdClass".into(),
        properties,
    }
}

/// get_user_locale(): the user's locale meta, with a fallback to get_locale().
pub(crate) fn user_locale<C: RestContext>(ctx: &mut C, id: i64) -> Result<Vec<u8>, RestError> {
    for hook in ["locale", "pre_determine_locale", "determine_locale"] {
        require_unhooked(ctx, hook)?;
    }
    Ok(match user_meta(ctx, id, "locale")? {
        Some(locale) if !locale.is_empty() => locale,
        _ => match wprs_options::get(ctx, "WPLANG", None)? {
            Value::String(site) if !site.is_empty() => site,
            _ => b"en_US".to_vec(),
        },
    })
}

/// The `core/get-user-info` ability's execute callback for the current user:
/// every field, in the order the ability registers them.
pub(crate) fn ability_user_info<C: RestContext>(
    ctx: &mut C,
) -> Result<Vec<(&'static str, Value)>, RestError> {
    let id = wprs_auth::capabilities::CapabilityContext::current_user_id(ctx) as i64;
    let prefix = ctx.table_prefix();
    let Some(user) = ctx
        .query_rows(&format!(
            "SELECT * FROM {prefix}users WHERE ID = {id} LIMIT 1"
        ))?
        .into_iter()
        .next()
    else {
        return crate::unsupported("a current user without a users row");
    };
    let caps_user = wprs_auth::capabilities::get_userdata(ctx, &Value::Int(id))
        .map_err(|e| RestError::Unsupported(format!("{e:?}")))?
        .ok_or_else(|| RestError::Unsupported("a current user without capabilities".into()))?;
    let roles = list(
        caps_user
            .roles
            .iter()
            .map(|role| match role {
                Key::String(s) => text(s),
                Key::Int(n) => Value::Int(*n),
            })
            .collect(),
    );
    let locale = user_locale(ctx, id)?;
    let first_name = user_meta(ctx, id, "first_name")?.unwrap_or_default();
    let last_name = user_meta(ctx, id, "last_name")?.unwrap_or_default();
    let nickname = user_meta(ctx, id, "nickname")?.unwrap_or_default();
    Ok(vec![
        ("id", Value::Int(id)),
        ("display_name", text(&field(&user, "display_name"))),
        ("user_nicename", text(&field(&user, "user_nicename"))),
        ("user_login", text(&field(&user, "user_login"))),
        ("roles", roles),
        ("locale", text(&locale)),
        ("first_name", text(&first_name)),
        ("last_name", text(&last_name)),
        ("nickname", text(&nickname)),
        ("description", text(&description(ctx, id)?)),
        ("user_url", text(&field(&user, "user_url"))),
    ])
}

/// WP_REST_Users_Controller::prepare_item_for_response in the edit context.
pub(crate) fn prepare_item_edit<C: RestContext>(
    ctx: &mut C,
    user: &Row,
) -> Result<RestResponse, RestError> {
    require_unhooked(ctx, "rest_prepare_user")?;
    let id = id_of(user);
    let nicename = field(user, "user_nicename");
    let first_name = user_meta(ctx, id, "first_name")?.unwrap_or_default();
    let last_name = user_meta(ctx, id, "last_name")?.unwrap_or_default();
    let nickname = user_meta(ctx, id, "nickname")?.unwrap_or_default();
    let locale = user_locale(ctx, id)?;
    // gmdate( 'c', strtotime( $user->user_registered ) ) in UTC.
    let registered = field(user, "user_registered");
    let registered = std::str::from_utf8(&registered)
        .ok()
        .and_then(|r| chrono::NaiveDateTime::parse_from_str(r, "%Y-%m-%d %H:%M:%S").ok())
        .ok_or_else(|| RestError::Unsupported("non-datetime user_registered".into()))?
        .format("%Y-%m-%dT%H:%M:%S+00:00")
        .to_string();
    let caps_user = wprs_auth::capabilities::get_userdata(ctx, &Value::Int(id))
        .map_err(|e| RestError::Unsupported(format!("{e:?}")))?
        .ok_or_else(|| RestError::Unsupported("a current user without capabilities".into()))?;
    let roles = list(
        caps_user
            .roles
            .iter()
            .map(|role| match role {
                Key::String(s) => text(s),
                Key::Int(n) => Value::Int(*n),
            })
            .collect(),
    );
    // The registered user meta: wp_persisted_preferences (an object).
    let prefix = ctx.table_prefix();
    let preferences = match user_meta(ctx, id, &format!("{prefix}persisted_preferences"))? {
        None => list(Vec::new()),
        Some(stored) => {
            let value = wprs_php::storage::decode_stored(&stored);
            if validate_preferences(&value).is_ok() {
                sanitize_preferences(ctx, value)?
            } else {
                Value::Null
            }
        }
    };
    let data = assoc(vec![
        ("id", Value::Int(id)),
        ("username", text(&field(user, "user_login"))),
        ("name", text(&field(user, "display_name"))),
        ("first_name", text(&first_name)),
        ("last_name", text(&last_name)),
        ("email", text(&field(user, "user_email"))),
        ("url", text(&field(user, "user_url"))),
        ("description", text(&description(ctx, id)?)),
        ("link", text(&author_posts_url(ctx, id, &nicename)?)),
        ("locale", text(&locale)),
        ("nickname", text(&nickname)),
        ("slug", text(&nicename)),
        ("roles", roles),
        ("registered_date", text(registered.as_bytes())),
        ("capabilities", object_of(caps_user.allcaps)),
        ("extra_capabilities", object_of(caps_user.caps)),
        ("avatar_urls", avatar_urls(ctx, &field(user, "user_email"))?),
        ("meta", assoc(vec![("persisted_preferences", preferences)])),
    ]);
    let mut response = RestResponse::new(data);
    let mut links = Links::new();
    let self_url = rest_url(ctx, format!("wp/v2/users/{id}").as_bytes())?;
    add_link(&mut links, "self", self_url, Vec::new());
    let collection = rest_url(ctx, b"wp/v2/users")?;
    add_link(&mut links, "collection", collection, Vec::new());
    response.links = links;
    Ok(response)
}

/// Text that the pre_user_* name filters (sanitize_text_field,
/// wp_filter_kses, _wp_specialchars) return unchanged.
fn stable_name(value: &[u8]) -> bool {
    value.iter().all(|c| {
        c.is_ascii_alphanumeric() || matches!(c, b' ' | b'_' | b'.' | b',' | b'-' | b'@' | b'\'')
    }) && !value.starts_with(b" ")
        && !value.ends_with(b" ")
        && !value.windows(2).any(|w| w == b"  ")
}

/// wp_update_user( array( 'ID' => $id ) ): the stored user and its
/// _get_additional_user_keys() meta go back through wp_insert_user(). Only
/// users whose stored values every save filter keeps are ported, so the
/// rewrite leaves the database unchanged.
fn update_user_noop<C: RestContext>(ctx: &mut C, user: &Row) -> Result<(), RestError> {
    for hook in [
        "pre_user_login",
        "pre_user_nicename",
        "pre_user_url",
        "pre_user_email",
        "pre_user_display_name",
        "pre_user_first_name",
        "pre_user_last_name",
        "pre_user_nickname",
        "pre_user_description",
        "illegal_user_logins",
        "user_contactmethods",
        "wp_pre_insert_user_data",
        "insert_user_meta",
        "insert_custom_user_meta",
        "profile_update",
        "update_user_metadata",
        "update_user_meta",
        "updated_user_meta",
        "add_user_metadata",
        "send_password_change_email",
        "send_email_change_email",
        "sanitize_user",
    ] {
        require_unhooked(ctx, hook)?;
    }
    let id = id_of(user);
    let login = field(user, "user_login");
    if login.is_empty()
        || login.len() > 60
        || !login
            .iter()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'@' | b'-'))
    {
        return unsupported("REST user updates whose login sanitize_user() would change");
    }
    let nicename = field(user, "user_nicename");
    if nicename.is_empty()
        || nicename.len() > 50
        || !nicename
            .iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'-'))
    {
        return unsupported("REST user updates whose nicename the save filters would change");
    }
    let prefix = ctx.table_prefix();
    if !ctx
        .query_column(&format!(
            "SELECT ID FROM {prefix}users WHERE user_nicename = '{}' AND user_login != '{}' LIMIT 1",
            String::from_utf8_lossy(&nicename),
            String::from_utf8_lossy(&login)
        ))?
        .is_empty()
    {
        return unsupported("nicename suffixes on REST user updates");
    }
    let url = field(user, "user_url");
    let plain_url = url.is_empty()
        || ((url.starts_with(b"http://") || url.starts_with(b"https://"))
            && url.iter().all(|c| {
                c.is_ascii_alphanumeric() || matches!(c, b':' | b'/' | b'.' | b'-' | b'_')
            }));
    let email = field(user, "user_email");
    let plain_email = email.iter().filter(|c| **c == b'@').count() == 1
        && email
            .iter()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'@' | b'.' | b'-' | b'_' | b'+'));
    let display = field(user, "display_name");
    if !plain_url || !plain_email || display.is_empty() || !stable_name(&display) {
        return unsupported("REST user updates whose stored fields the save filters would change");
    }
    for key in [
        "first_name",
        "last_name",
        "nickname",
        "description",
        "rich_editing",
        "syntax_highlighting",
        "infinite_scrolling",
        "comment_shortcuts",
        "admin_color",
        "use_ssl",
        "show_admin_bar_front",
        "locale",
    ] {
        // update_user_meta() adds a missing row.
        let Some(raw) = user_meta(ctx, id, key)? else {
            return unsupported(format!("REST user updates of users without {key} meta"));
        };
        let value = match wprs_php::storage::decode_stored(&raw) {
            Value::String(s) => s,
            _ => return unsupported("non-string user profile meta"),
        };
        let stable = match key {
            "first_name" | "last_name" | "description" => value.is_empty() || stable_name(&value),
            "nickname" => !value.is_empty() && stable_name(&value),
            "rich_editing"
            | "syntax_highlighting"
            | "infinite_scrolling"
            | "show_admin_bar_front" => !value.is_empty() && value != b"0",
            "comment_shortcuts" => value == b"true" || value == b"false",
            "admin_color" => {
                !value.is_empty()
                    && value != b"0"
                    && value.iter().all(|c| {
                        c.is_ascii_alphanumeric() || matches!(c, b' ' | b'_' | b'.' | b'-' | b'@')
                    })
            }
            "use_ssl" => value == b"0" || value == b"1",
            _ => true,
        };
        if !stable {
            return unsupported(format!(
                "REST user updates whose {key} meta the save would change"
            ));
        }
    }
    Ok(())
}

/// True when a users/me update carries none of the editable user fields,
/// only (at most) `meta`: the persisted-preferences request of the editors.
pub(crate) fn preferences_only(args: &PhpArray) -> bool {
    ![
        "username",
        "name",
        "first_name",
        "last_name",
        "email",
        "url",
        "description",
        "locale",
        "nickname",
        "slug",
        "roles",
        "password",
    ]
    .iter()
    .any(|name| {
        args.get(&Key::from_bytes(name.as_bytes().to_vec()))
            .is_some_and(|value| !matches!(value, Value::Null))
    })
}

/// WP_REST_Users_Controller::update_current_item for the request the
/// editors' preferences persistence sends: `meta.persisted_preferences`.
pub(crate) fn update_current_item<C: RestContext>(ctx: &mut C, args: &PhpArray) -> Outcome {
    for (key, _) in args.iter() {
        if !matches!(key, Key::String(k) if matches!(k.as_slice(), b"meta" | b"rest_route" | b"_locale" | b"context" | b"_fields"))
        {
            return unsupported(format!(
                "REST user updates of {} (only persisted preferences are ported)",
                match key {
                    Key::String(k) => String::from_utf8_lossy(k).into_owned(),
                    Key::Int(i) => i.to_string(),
                }
            ));
        }
    }
    for hook in [
        "rest_insert_user",
        "rest_after_insert_user",
        "rest_pre_insert_user",
    ] {
        require_unhooked(ctx, hook)?;
    }
    let id = wprs_auth::capabilities::CapabilityContext::current_user_id(ctx) as i64;
    let prefix = ctx.table_prefix();
    let Some(user) = ctx
        .query_rows(&format!(
            "SELECT * FROM {prefix}users WHERE ID = {id} LIMIT 1"
        ))?
        .into_iter()
        .next()
    else {
        return unsupported("a current user without a users row");
    };
    update_user_noop(ctx, &user)?;
    if let Some(error) = write_persisted_preferences(ctx, id, args)? {
        return Ok(Ok(error));
    }
    Ok(Ok(prepare_item_edit(ctx, &user)?))
}

enum PreferencesSchemaError {
    Object,
    ModifiedType,
    ModifiedDate,
}

impl PreferencesSchemaError {
    fn response(self) -> RestResponse {
        let (param, expected) = match self {
            Self::Object => ("meta.persisted_preferences", "object"),
            Self::ModifiedType => ("meta.persisted_preferences[_modified]", "string"),
            Self::ModifiedDate => {
                return RestErrorResponse {
                    code: "rest_invalid_date",
                    message: "Invalid date.",
                    status: 400,
                }
                .into_response();
            }
        };
        let mut response = crate::users_create::error_response(
            400,
            "rest_invalid_type",
            &format!("{param} is not of type {expected}."),
            vec![("status", Value::Int(400))],
        );
        if let Value::Array(body) = &mut response.data {
            body.insert(
                Key::from_bytes(b"additional_data".to_vec()),
                list(vec![assoc(vec![("param", text(param.as_bytes()))])]),
            );
        }
        response
    }
}

/// The object schema registered by wp_register_persisted_preferences_meta().
fn validate_preferences(value: &Value) -> Result<(), PreferencesSchemaError> {
    let properties = match value {
        Value::Array(properties) => properties,
        Value::String(s) if s.is_empty() => return Ok(()),
        _ => return Err(PreferencesSchemaError::Object),
    };
    match properties.get(&Key::from_bytes(b"_modified".to_vec())) {
        None => Ok(()),
        Some(Value::String(date)) => {
            // PCRE's end anchor accepts a final newline and strtotime ignores it.
            let date = date.strip_suffix(b"\n").unwrap_or(date);
            if wprs_query::date_query::rest_date_valid(date) == Some(true) {
                Ok(())
            } else {
                Err(PreferencesSchemaError::ModifiedDate)
            }
        }
        Some(_) => Err(PreferencesSchemaError::ModifiedType),
    }
}

fn sanitize_preferences<C: RestContext>(ctx: &mut C, value: Value) -> Result<Value, RestError> {
    let Value::Array(mut preferences) = value else {
        // An empty string is the other object-like value accepted by the schema.
        return Ok(list(Vec::new()));
    };
    if let Some(modified) = preferences.get_mut(&Key::from_bytes(b"_modified".to_vec())) {
        *modified = wprs_formatting::text::sanitize_text_field(ctx, modified.clone())
            .map_err(crate::users_create::format_error)?;
    }
    Ok(Value::Array(preferences))
}

/// WP_REST_Meta_Fields::update_value() runs after the user and roles are saved
/// and visits registered fields only.
pub(crate) fn write_persisted_preferences<C: RestContext>(
    ctx: &mut C,
    id: i64,
    args: &PhpArray,
) -> Result<Option<RestResponse>, RestError> {
    let Some(Value::Array(meta)) = args.get(&Key::from_bytes(b"meta".to_vec())) else {
        return Ok(None);
    };
    let Some(value) = meta.get(&Key::from_bytes(b"persisted_preferences".to_vec())) else {
        return Ok(None);
    };
    if matches!(value, Value::Null) {
        return Ok(delete_persisted_preferences(ctx, id)?.map(RestErrorResponse::into_response));
    }
    if let Err(error) = validate_preferences(value) {
        return Ok(Some(error.response()));
    }
    let value = sanitize_preferences(ctx, value.clone())?;
    let prefix = ctx.table_prefix();
    let key = format!("{prefix}persisted_preferences");
    let stored = ctx.query_column(&format!(
        "SELECT meta_value FROM {prefix}usermeta WHERE user_id = {id} AND meta_key = '{key}' ORDER BY umeta_id"
    ))?;
    if stored.len() == 1 && wprs_php::storage::decode_stored(&stored[0]) == value {
        return Ok(None);
    }
    require_unhooked(ctx, &format!("sanitize_user_meta_{key}"))?;
    // register_meta()'s default auth callback (__return_true) sits on
    // auth_user_meta_{key}; map_meta_cap( 'edit_user_meta' ) applies it.
    if !crate::can(
        ctx,
        b"edit_user_meta",
        &[Value::Int(id), text(key.as_bytes())],
    )? {
        return Ok(Some(RestErrorResponse {
            code: "rest_cannot_update",
            message: "Sorry, you are not allowed to edit the persisted_preferences custom field.",
            status: crate::auth_required_code(ctx),
        }.into_response()));
    }
    wprs_model::meta::update(
        ctx,
        wprs_model::meta::MetaType::User,
        id as u64,
        key.as_bytes(),
        value,
    )
    .map_err(|e| RestError::Unsupported(format!("user meta update: {e:?}")))?;
    Ok(None)
}

/// WP_REST_Meta_Fields::update_value() for a null `persisted_preferences`,
/// then delete_meta_value().
fn delete_persisted_preferences<C: RestContext>(
    ctx: &mut C,
    id: i64,
) -> Result<Option<RestErrorResponse>, RestError> {
    let prefix = ctx.table_prefix();
    let key = format!("{prefix}persisted_preferences");
    let stored = ctx.query_column(&format!(
        "SELECT meta_value FROM {prefix}usermeta WHERE user_id = {id} AND meta_key = '{key}' ORDER BY umeta_id"
    ))?;
    if stored.first().is_some_and(|first| {
        validate_preferences(&wprs_php::storage::decode_stored(first)).is_err()
    }) {
        return Ok(Some(RestErrorResponse {
            code: "rest_invalid_stored_value",
            message: "The persisted_preferences property has an invalid stored value, and cannot be updated to null.",
            status: 500,
        }));
    }
    if !crate::can(
        ctx,
        b"delete_user_meta",
        &[Value::Int(id), text(key.as_bytes())],
    )? {
        return Ok(Some(RestErrorResponse {
            code: "rest_cannot_delete",
            message: "Sorry, you are not allowed to edit the persisted_preferences custom field.",
            status: crate::auth_required_code(ctx),
        }));
    }
    if stored.is_empty() {
        return Ok(None);
    }
    if !wprs_model::meta::delete(
        ctx,
        wprs_model::meta::MetaType::User,
        id as u64,
        key.as_bytes(),
    )
    .map_err(|e| RestError::Unsupported(format!("user meta delete: {e:?}")))?
    {
        return Ok(Some(RestErrorResponse {
            code: "rest_meta_database_error",
            message: "Could not delete meta value from database.",
            status: 500,
        }));
    }
    Ok(None)
}

/// The current user's ID, for the users/me routes.
fn current_id<C: RestContext>(ctx: &C) -> i64 {
    wprs_auth::capabilities::CapabilityContext::current_user_id(ctx) as i64
}

/// The arguments of a user create or update: users_create::validate, which
/// the validators() pass already ran on the same request.
fn user_args<C: RestContext>(
    ctx: &mut C,
    args: &PhpArray,
    creating: bool,
) -> Result<Result<PhpArray, RestResponse>, RestError> {
    crate::users_create::validate(ctx, args, creating)
}

/// This module's REST handlers (see `crate::handlers`).
pub(crate) fn handlers<C: RestContext + 'static>() -> Vec<crate::handlers::Handler<C>> {
    use crate::handlers::{CREATABLE, DELETABLE, EDITABLE, Handler, READABLE};
    vec![
        Handler::new("/wp/v2/users", READABLE, |ctx, c| get_items(ctx, c.query)),
        Handler::new("/wp/v2/users", CREATABLE, |ctx, c| {
            match user_args(ctx, c.args, true)? {
                Ok(args) => crate::users_create::create(ctx, &args),
                Err(response) => Ok(Ok(response)),
            }
        }),
        Handler::new(r"/wp/v2/users/(?P<id>[\d]+)", READABLE, |ctx, c| {
            get_item(ctx, c.matched, c.query)
        }),
        Handler::new(
            r"/wp/v2/users/(?P<id>[\d]+)",
            EDITABLE,
            |ctx, c| match user_args(ctx, c.args, false)? {
                Ok(args) => crate::users_update::update(ctx, c.matched, &args),
                Err(response) => Ok(Ok(response)),
            },
        ),
        Handler::new(r"/wp/v2/users/(?P<id>[\d]+)", DELETABLE, |ctx, c| {
            crate::users_delete::delete(ctx, matched_id(c.matched), c.args)
        }),
        Handler::new("/wp/v2/users/me", READABLE, |ctx, c| {
            get_current_item(ctx, c.query)
        }),
        Handler::new("/wp/v2/users/me", EDITABLE, |ctx, c| {
            match user_args(ctx, c.args, false)? {
                Ok(args) if preferences_only(&args) => update_current_item(ctx, c.args),
                Ok(args) => crate::users_update::update_for(ctx, current_id(ctx), &args),
                Err(response) => Ok(Ok(response)),
            }
        }),
        Handler::new("/wp/v2/users/me", DELETABLE, |ctx, c| {
            crate::users_delete::delete(ctx, current_id(ctx), c.args)
        }),
    ]
}

/// has_valid_params for the user writes: users_create::validate for create
/// and update, and the required `reassign` of both DELETE routes.
pub(crate) fn validators<C: RestContext>() -> Vec<crate::handlers::Validator<C>> {
    use crate::handlers::{CREATABLE, DELETABLE, EDITABLE, Validator, missing_params_response};
    fn reassign<C: RestContext>(
        _: &mut C,
        v: &crate::handlers::Validate<'_>,
    ) -> Result<Option<RestResponse>, RestError> {
        Ok(crate::users_delete::missing_reassign(v.args)
            .then(|| missing_params_response(&["reassign"])))
    }
    fn write<C: RestContext>(
        ctx: &mut C,
        v: &crate::handlers::Validate<'_>,
        creating: bool,
    ) -> Result<Option<RestResponse>, RestError> {
        Ok(user_args(ctx, v.args, creating)?.err())
    }
    vec![
        Validator::new("/wp/v2/users", CREATABLE, |ctx, v| write(ctx, v, true)),
        Validator::new(r"/wp/v2/users/(?P<id>[\d]+)", EDITABLE, |ctx, v| {
            write(ctx, v, false)
        }),
        Validator::new("/wp/v2/users/me", EDITABLE, |ctx, v| write(ctx, v, false)),
        Validator::new(r"/wp/v2/users/(?P<id>[\d]+)", DELETABLE, reassign),
        Validator::new("/wp/v2/users/me", DELETABLE, reassign),
    ]
}

/// create_item_permissions_check().
fn create_permission<C: RestContext>(ctx: &mut C) -> crate::handlers::Verdict {
    if crate::can(ctx, b"create_users", &[])? {
        Ok(Ok(()))
    } else {
        Ok(Err(RestErrorResponse {
            code: "rest_cannot_create_user",
            message: "Sorry, you are not allowed to create new users.",
            status: crate::auth_required_code(ctx),
        }))
    }
}

/// The route's `id` parameter as (int) $request['id'].
fn matched_id(matched: &Matched) -> i64 {
    Value::String(matched.param("id").unwrap_or_default().to_vec()).to_int()
}

/// The permission_callback of each endpoint.
pub(crate) fn permissions<C: RestContext>() -> Vec<crate::handlers::Permission<C>> {
    use crate::handlers::{CREATABLE, DELETABLE, EDITABLE, Permission, READABLE};
    vec![
        Permission::new("/wp/v2/users", READABLE, |ctx, c| {
            get_items_permission(ctx, c.query)
        }),
        Permission::new("/wp/v2/users", CREATABLE, |ctx, _| create_permission(ctx)),
        Permission::new(r"/wp/v2/users/(?P<id>[\d]+)", READABLE, |ctx, c| {
            get_item_permission(ctx, c.matched, c.query)
        }),
        Permission::new(r"/wp/v2/users/(?P<id>[\d]+)", EDITABLE, |ctx, c| {
            crate::users_update::permission(ctx, c.matched, c.args)
        }),
        Permission::new(r"/wp/v2/users/(?P<id>[\d]+)", DELETABLE, |ctx, c| {
            write_permission(ctx, matched_id(c.matched), true)
        }),
        Permission::new("/wp/v2/users/me", READABLE, |_, _| Ok(Ok(()))),
        Permission::new("/wp/v2/users/me", EDITABLE, |ctx, c| {
            crate::users_update::permission_for(ctx, current_id(ctx), c.args)
        }),
        Permission::new("/wp/v2/users/me", DELETABLE, |ctx, _| {
            write_permission(ctx, current_id(ctx), true)
        }),
    ]
}
