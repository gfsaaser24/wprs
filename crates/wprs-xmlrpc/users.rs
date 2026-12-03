//! XML-RPC user and profile methods:
//! `_prepare_user`, `wp_getUser`, `wp_getUsers`, `wp_getProfile`,
//! `wp_editProfile`, `wp_getAuthors`, `blogger_getUserInfo`.

use super::ixr_server::{CallOutcome, IxrError, convert_date, key, text};
use super::server::{WpXmlrpcServer, extract_credentials};
use crate::Ctx;
use wprs_auth::capabilities::{current_user_can, get_userdata};
use wprs_auth::roles::get_role;
use wprs_formatting::deep::wp_unslash;
use wprs_hooks::{apply_filters, do_action};
use wprs_model::ModelError;
use wprs_model::user::{UserUpdate, update_user};
use wprs_php::{Key, PhpArray, Value};
use wprs_query::{QueryContext, Row};

struct UserRecord {
    id: i64,
    user_login: Vec<u8>,
    user_nicename: Vec<u8>,
    user_email: Vec<u8>,
    user_url: Vec<u8>,
    user_registered: Vec<u8>,
    display_name: Vec<u8>,
    first_name: Vec<u8>,
    last_name: Vec<u8>,
    nickname: Vec<u8>,
    description: Vec<u8>,
    roles: PhpArray,
}

fn row_field(row: &Row, col: &str) -> Vec<u8> {
    row.iter()
        .find(|(k, _)| k == col)
        .and_then(|(_, v)| v.clone())
        .unwrap_or_default()
}

fn user_meta_single(ctx: &mut Ctx, user_id: i64, meta_key: &str) -> Result<Vec<u8>, String> {
    let prefix = ctx.table_prefix();
    let escaped_key = String::from_utf8_lossy(&wprs_db::esc_sql(meta_key.as_bytes())).into_owned();
    let rows = ctx
        .query_column(&format!(
            "SELECT meta_value FROM {prefix}usermeta WHERE user_id = {user_id} AND meta_key = '{escaped_key}' ORDER BY umeta_id ASC LIMIT 1"
        ))
        .map_err(|e| e.to_string())?;
    Ok(rows.into_iter().next().unwrap_or_default())
}

fn load_user_record(ctx: &mut Ctx, user_id: i64) -> Result<Option<UserRecord>, String> {
    if user_id <= 0 {
        return Ok(None);
    }
    let prefix = ctx.table_prefix();
    let rows = ctx
        .query_rows(&format!(
            "SELECT ID, user_login, user_nicename, user_email, user_url, user_registered, display_name FROM {prefix}users WHERE ID = {user_id} LIMIT 1"
        ))
        .map_err(|e| e.to_string())?;
    let Some(row) = rows.first() else {
        return Ok(None);
    };
    let cap_user = get_userdata(ctx, &Value::Int(user_id))
        .map_err(|e| format!("{e:?}"))?
        .ok_or_else(|| "missing user data".to_string())?;
    let mut roles = PhpArray::new();
    for (idx, role_key) in cap_user.roles.iter().enumerate() {
        let val = match role_key {
            Key::String(s) => Value::String(s.clone()),
            Key::Int(n) => Value::Int(*n),
        };
        roles.insert(Key::Int(idx as i64), val);
    }
    Ok(Some(UserRecord {
        id: user_id,
        user_login: row_field(row, "user_login"),
        user_nicename: row_field(row, "user_nicename"),
        user_email: row_field(row, "user_email"),
        user_url: row_field(row, "user_url"),
        user_registered: row_field(row, "user_registered"),
        display_name: row_field(row, "display_name"),
        first_name: user_meta_single(ctx, user_id, "first_name")?,
        last_name: user_meta_single(ctx, user_id, "last_name")?,
        nickname: user_meta_single(ctx, user_id, "nickname")?,
        description: user_meta_single(ctx, user_id, "description")?,
        roles,
    }))
}

fn default_user_fields(ctx: &mut Ctx, method: &str) -> Result<PhpArray, String> {
    let mut def = PhpArray::new();
    def.insert(Key::Int(0), text("all"));
    let filtered = apply_filters(
        ctx,
        "xmlrpc_default_user_fields",
        Value::Array(def),
        &[text(method)],
    );
    match filtered {
        Value::Array(a) => Ok(a),
        _ => Ok(PhpArray::new()),
    }
}

fn fields_has_strict(fields: &PhpArray, needle: &[u8]) -> bool {
    fields
        .iter()
        .any(|(_, v)| matches!(v, Value::String(s) if s.as_slice() == needle))
}

/// `wp_xmlrpc_server::_prepare_user( $user, $fields )`.
pub fn prepare_user(ctx: &mut Ctx, user_id: i64, fields: &PhpArray) -> Result<Value, String> {
    let Some(user) = load_user_record(ctx, user_id)? else {
        return Err("missing user record".into());
    };
    let registered = convert_date(ctx, &user.user_registered)?;

    let all_fields: [(&str, Value); 11] = [
        ("username", Value::String(user.user_login)),
        ("first_name", Value::String(user.first_name)),
        ("last_name", Value::String(user.last_name)),
        ("registered", registered),
        ("bio", Value::String(user.description)),
        ("email", Value::String(user.user_email)),
        ("nickname", Value::String(user.nickname)),
        ("nicename", Value::String(user.user_nicename)),
        ("url", Value::String(user.user_url)),
        ("display_name", Value::String(user.display_name)),
        ("roles", Value::Array(user.roles)),
    ];

    let mut out = PhpArray::new();
    out.insert(
        key("user_id"),
        Value::String(user.id.to_string().into_bytes()),
    );

    if fields_has_strict(fields, b"all") {
        for (name, val) in all_fields {
            out.insert(key(name), val);
        }
    } else {
        let mut effective = fields.clone();
        if fields_has_strict(&effective, b"basic") {
            for (next, basic) in (effective.iter().count() as i64..).zip([
                "username",
                "email",
                "registered",
                "display_name",
                "nicename",
            ]) {
                effective.insert(Key::Int(next), text(basic));
            }
        }
        // array_intersect_key( $user_fields, array_flip( $fields ) ):
        // array_flip accepts string and integer values; preserve $user_fields order.
        for (name, val) in all_fields {
            let want = effective.iter().any(|(_, v)| match v {
                Value::String(s) => s.as_slice() == name.as_bytes(),
                Value::Int(i) => i.to_string().as_bytes() == name.as_bytes(),
                _ => false,
            });
            if want {
                out.insert(key(name), val);
            }
        }
    }

    let mut user_obj = PhpArray::new();
    user_obj.insert(key("ID"), Value::Int(user.id));
    let user_val = Value::Object {
        class: "WP_User".into(),
        properties: user_obj,
    };
    Ok(apply_filters(
        ctx,
        "xmlrpc_prepare_user",
        Value::Array(out),
        &[user_val, Value::Array(fields.clone())],
    ))
}

fn fields_arg(ctx: &mut Ctx, args: &Value, index: i64, method: &str) -> Result<PhpArray, String> {
    if let Value::Array(arr) = args
        && let Some(val) = arr.get(&Key::Int(index))
        && !matches!(val, Value::Null)
    {
        return Ok(match val {
            Value::Array(a) => a.clone(),
            _ => PhpArray::new(),
        });
    }
    default_user_fields(ctx, method)
}

/// `wp_xmlrpc_server::wp_getUser( $args )`.
pub fn wp_get_user(server: &mut WpXmlrpcServer, ctx: &mut Ctx, mut args: Value) -> CallOutcome {
    if let Err(err) = server.minimum_args(&args, 4) {
        return CallOutcome::Fault(err);
    }
    WpXmlrpcServer::escape(&mut args);
    let (username, password) = extract_credentials(&args, 1, 2);
    let user_id = match &args {
        Value::Array(arr) => arr.get(&Key::Int(3)).map_or(0, Value::to_int),
        _ => 0,
    };
    let fields = match fields_arg(ctx, &args, 4, "wp.getUser") {
        Ok(f) => f,
        Err(e) => return CallOutcome::Unsupported(e),
    };

    if let Err(fail) = server.login(ctx, &username, &password) {
        return fail.into_outcome();
    }

    do_action(ctx, "xmlrpc_call", &[text("wp.getUser"), args.clone()]);

    match current_user_can(ctx, b"edit_user", &[Value::Int(user_id)]) {
        Ok(true) => {}
        Ok(false) => {
            return CallOutcome::Fault(IxrError::new(
                401,
                "Sorry, you are not allowed to edit this user.",
            ));
        }
        Err(e) => return CallOutcome::Unsupported(format!("{e:?}")),
    }

    match get_userdata(ctx, &Value::Int(user_id)) {
        Ok(Some(_)) => {}
        Ok(None) => return CallOutcome::Fault(IxrError::new(404, "Invalid user ID.")),
        Err(e) => return CallOutcome::Unsupported(format!("{e:?}")),
    }

    match prepare_user(ctx, user_id, &fields) {
        Ok(v) => CallOutcome::Value(v),
        Err(e) => CallOutcome::Unsupported(e),
    }
}

/// `wp_xmlrpc_server::wp_getUsers( $args )`.
pub fn wp_get_users(server: &mut WpXmlrpcServer, ctx: &mut Ctx, mut args: Value) -> CallOutcome {
    if let Err(err) = server.minimum_args(&args, 3) {
        return CallOutcome::Fault(err);
    }
    WpXmlrpcServer::escape(&mut args);
    let (username, password) = extract_credentials(&args, 1, 2);
    let filter = match &args {
        Value::Array(arr) => match arr.get(&Key::Int(3)) {
            Some(Value::Array(f)) => f.clone(),
            _ => PhpArray::new(),
        },
        _ => PhpArray::new(),
    };
    let fields = match fields_arg(ctx, &args, 4, "wp.getUsers") {
        Ok(f) => f,
        Err(e) => return CallOutcome::Unsupported(e),
    };

    if let Err(fail) = server.login(ctx, &username, &password) {
        return fail.into_outcome();
    }

    do_action(ctx, "xmlrpc_call", &[text("wp.getUsers"), args.clone()]);

    match current_user_can(ctx, b"list_users", &[]) {
        Ok(true) => {}
        Ok(false) => {
            return CallOutcome::Fault(IxrError::new(
                401,
                "Sorry, you are not allowed to list users.",
            ));
        }
        Err(e) => return CallOutcome::Unsupported(format!("{e:?}")),
    }

    let mut query = PhpArray::new();
    query.insert(key("count_total"), Value::Bool(false));

    let number = match filter.get(&key("number")) {
        Some(v) if !matches!(v, Value::Null) => v.to_int().saturating_abs(),
        _ => 50,
    };
    let offset = match filter.get(&key("offset")) {
        Some(v) if !matches!(v, Value::Null) => v.to_int().saturating_abs(),
        _ => 0,
    };
    query.insert(key("number"), Value::Int(number));
    query.insert(key("offset"), Value::Int(offset));

    if let Some(orderby) = filter.get(&key("orderby"))
        && !matches!(orderby, Value::Null)
    {
        query.insert(key("orderby"), orderby.clone());
        if let Some(order) = filter.get(&key("order"))
            && !matches!(order, Value::Null)
        {
            query.insert(key("order"), order.clone());
        }
    }

    if let Some(role) = filter.get(&key("role"))
        && !matches!(role, Value::Null)
    {
        let role_bytes = role.to_string_bytes();
        match get_role(ctx, &role_bytes) {
            Ok(Some(_)) => {}
            Ok(None) => return CallOutcome::Fault(IxrError::new(403, "Invalid role.")),
            Err(e) => return CallOutcome::Unsupported(e.to_string()),
        }
        query.insert(key("role"), role.clone());
    }

    if let Some(who) = filter.get(&key("who"))
        && !matches!(who, Value::Null)
    {
        query.insert(key("who"), who.clone());
    }

    let result = match wprs_query::user_query::query(ctx, &query) {
        Ok(r) => r,
        Err(e) => return CallOutcome::Unsupported(format!("{e:?}")),
    };

    let mut out = PhpArray::new();
    let mut idx = 0_i64;
    for uid in result.ids {
        let can = match current_user_can(ctx, b"edit_user", &[Value::Int(uid)]) {
            Ok(v) => v,
            Err(e) => return CallOutcome::Unsupported(format!("{e:?}")),
        };
        if can {
            match prepare_user(ctx, uid, &fields) {
                Ok(prepared) => {
                    out.insert(Key::Int(idx), prepared);
                    idx += 1;
                }
                Err(e) => return CallOutcome::Unsupported(e),
            }
        }
    }
    CallOutcome::Value(Value::Array(out))
}

/// `wp_xmlrpc_server::wp_getProfile( $args )`.
pub fn wp_get_profile(server: &mut WpXmlrpcServer, ctx: &mut Ctx, mut args: Value) -> CallOutcome {
    if let Err(err) = server.minimum_args(&args, 3) {
        return CallOutcome::Fault(err);
    }
    WpXmlrpcServer::escape(&mut args);
    let (username, password) = extract_credentials(&args, 1, 2);
    let fields = match fields_arg(ctx, &args, 3, "wp.getProfile") {
        Ok(f) => f,
        Err(e) => return CallOutcome::Unsupported(e),
    };

    let user_id = match server.login(ctx, &username, &password) {
        Ok(id) => id as i64,
        Err(fail) => return fail.into_outcome(),
    };

    do_action(ctx, "xmlrpc_call", &[text("wp.getProfile"), args.clone()]);

    match current_user_can(ctx, b"edit_user", &[Value::Int(user_id)]) {
        Ok(true) => {}
        Ok(false) => {
            return CallOutcome::Fault(IxrError::new(
                401,
                "Sorry, you are not allowed to edit your profile.",
            ));
        }
        Err(e) => return CallOutcome::Unsupported(format!("{e:?}")),
    }

    match prepare_user(ctx, user_id, &fields) {
        Ok(v) => CallOutcome::Value(v),
        Err(e) => CallOutcome::Unsupported(e),
    }
}

/// `wp_xmlrpc_server::wp_editProfile( $args )`.
pub fn wp_edit_profile(server: &mut WpXmlrpcServer, ctx: &mut Ctx, mut args: Value) -> CallOutcome {
    if let Err(err) = server.minimum_args(&args, 4) {
        return CallOutcome::Fault(err);
    }
    WpXmlrpcServer::escape(&mut args);
    let (username, password) = extract_credentials(&args, 1, 2);
    let content_struct = match &args {
        Value::Array(arr) => match arr.get(&Key::Int(3)) {
            Some(Value::Array(s)) => s.clone(),
            _ => PhpArray::new(),
        },
        _ => PhpArray::new(),
    };

    let user_id = match server.login(ctx, &username, &password) {
        Ok(id) => id,
        Err(fail) => return fail.into_outcome(),
    };

    do_action(ctx, "xmlrpc_call", &[text("wp.editProfile"), args.clone()]);

    match current_user_can(ctx, b"edit_user", &[Value::Int(user_id as i64)]) {
        Ok(true) => {}
        Ok(false) => {
            return CallOutcome::Fault(IxrError::new(
                401,
                "Sorry, you are not allowed to edit your profile.",
            ));
        }
        Err(e) => return CallOutcome::Unsupported(format!("{e:?}")),
    }

    let opt_unslashed = |name: &str| -> Option<Vec<u8>> {
        let v = content_struct.get(&key(name))?;
        if matches!(v, Value::Null) {
            return None;
        }
        Some(wp_unslash(v.clone()).to_string_bytes())
    };

    let first_name = opt_unslashed("first_name");
    let last_name = opt_unslashed("last_name");
    let url = opt_unslashed("url");
    let display_name = opt_unslashed("display_name");
    let nickname = opt_unslashed("nickname");
    let nicename = opt_unslashed("nicename");
    let bio = opt_unslashed("bio");

    let update = UserUpdate {
        first_name: first_name.as_deref(),
        last_name: last_name.as_deref(),
        url: url.as_deref(),
        display_name: display_name.as_deref(),
        nickname: nickname.as_deref(),
        nicename: nicename.as_deref(),
        description: bio.as_deref(),
        ..UserUpdate::default()
    };

    match update_user(ctx, user_id, &update) {
        Ok(()) => {
            wprs_query::cache::clean_user_cache(ctx, &[user_id as i64]);
            CallOutcome::Value(Value::Bool(true))
        }
        Err(ModelError::Invalid(_, msg)) => CallOutcome::Fault(IxrError::new(500, msg)),
        Err(e) => CallOutcome::Unsupported(format!("{e:?}")),
    }
}

/// `wp_xmlrpc_server::wp_getAuthors( $args )`.
pub fn wp_get_authors(server: &mut WpXmlrpcServer, ctx: &mut Ctx, mut args: Value) -> CallOutcome {
    WpXmlrpcServer::escape(&mut args);
    let (username, password) = extract_credentials(&args, 1, 2);

    if let Err(fail) = server.login(ctx, &username, &password) {
        return fail.into_outcome();
    }

    match current_user_can(ctx, b"edit_posts", &[]) {
        Ok(true) => {}
        Ok(false) => {
            return CallOutcome::Fault(IxrError::new(
                401,
                "Sorry, you are not allowed to edit posts.",
            ));
        }
        Err(e) => return CallOutcome::Unsupported(format!("{e:?}")),
    }

    do_action(ctx, "xmlrpc_call", &[text("wp.getAuthors"), args.clone()]);

    let mut query = PhpArray::new();
    query.insert(key("count_total"), Value::Bool(false));
    let result = match wprs_query::user_query::query(ctx, &query) {
        Ok(r) => r,
        Err(e) => return CallOutcome::Unsupported(format!("{e:?}")),
    };

    let prefix = ctx.table_prefix();
    let mut authors = PhpArray::new();
    let mut idx = 0_i64;
    for uid in result.ids {
        let rows = match ctx.query_rows(&format!(
            "SELECT ID, user_login, display_name FROM {prefix}users WHERE ID = {uid} LIMIT 1"
        )) {
            Ok(r) => r,
            Err(e) => return CallOutcome::Unsupported(e.to_string()),
        };
        if let Some(row) = rows.first() {
            let mut entry = PhpArray::new();
            // get_users( array( 'fields' => array( 'ID', 'user_login', 'display_name' ) ) )
            // returns stdClass rows where $user->ID is a string from MySQL.
            entry.insert(key("user_id"), Value::String(row_field(row, "ID")));
            entry.insert(
                key("user_login"),
                Value::String(row_field(row, "user_login")),
            );
            entry.insert(
                key("display_name"),
                Value::String(row_field(row, "display_name")),
            );
            authors.insert(Key::Int(idx), Value::Array(entry));
            idx += 1;
        }
    }
    CallOutcome::Value(Value::Array(authors))
}

/// `wp_xmlrpc_server::blogger_getUserInfo( $args )`.
pub fn blogger_get_user_info(
    server: &mut WpXmlrpcServer,
    ctx: &mut Ctx,
    mut args: Value,
) -> CallOutcome {
    WpXmlrpcServer::escape(&mut args);
    let (username, password) = extract_credentials(&args, 1, 2);

    let user_id = match server.login(ctx, &username, &password) {
        Ok(id) => id as i64,
        Err(fail) => return fail.into_outcome(),
    };

    match current_user_can(ctx, b"edit_posts", &[]) {
        Ok(true) => {}
        Ok(false) => {
            return CallOutcome::Fault(IxrError::new(
                401,
                "Sorry, you are not allowed to access user data on this site.",
            ));
        }
        Err(e) => return CallOutcome::Unsupported(format!("{e:?}")),
    }

    do_action(
        ctx,
        "xmlrpc_call",
        &[text("blogger.getUserInfo"), args.clone()],
    );

    let user = match load_user_record(ctx, user_id) {
        Ok(Some(u)) => u,
        Ok(None) => return CallOutcome::Unsupported("missing logged-in user".into()),
        Err(e) => return CallOutcome::Unsupported(e),
    };

    let mut out = PhpArray::new();
    out.insert(key("nickname"), Value::String(user.nickname));
    out.insert(key("userid"), Value::Int(user.id));
    out.insert(key("url"), Value::String(user.user_url));
    out.insert(key("lastname"), Value::String(user.last_name));
    out.insert(key("firstname"), Value::String(user.first_name));
    CallOutcome::Value(Value::Array(out))
}
