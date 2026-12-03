//! `wp-includes/user.php` privacy notification, exporter, dropdown, and admin
//! notice functions and hooks.

use crate::Ctx;
use wprs_db::Field;
use wprs_hooks::{apply_filters, apply_filters_deprecated};
use wprs_mail::notify::{Quotes, wp_specialchars_decode};
use wprs_model::RowContext;
use wprs_php::{Key, PhpArray, Value};
use wprs_query::QueryContext;

type Result<T> = std::result::Result<T, String>;

fn key(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

fn text(bytes: &[u8]) -> Value {
    Value::String(bytes.to_vec())
}

fn str_replace(haystack: &[u8], needle: &[u8], replacement: &[u8]) -> Vec<u8> {
    if needle.is_empty() {
        return haystack.to_vec();
    }
    let mut out = Vec::with_capacity(haystack.len());
    let mut i = 0;
    while i + needle.len() <= haystack.len() {
        if &haystack[i..i + needle.len()] == needle {
            out.extend_from_slice(replacement);
            i += needle.len();
        } else {
            out.push(haystack[i]);
            i += 1;
        }
    }
    out.extend_from_slice(&haystack[i..]);
    out
}

fn option_bytes(ctx: &mut Ctx, name: &str) -> Result<Vec<u8>> {
    Ok(wprs_options::get(ctx, name, None)
        .map_err(|e| format!("{e:?}"))?
        .to_string_bytes())
}

fn sanitize_url(ctx: &mut Ctx, url: &[u8]) -> Result<Vec<u8>> {
    match wprs_formatting::url::sanitize_url(ctx, text(url), Value::Null) {
        Ok(Value::String(u)) => Ok(u),
        Ok(_) => Err("non-string sanitize_url result".into()),
        Err(e) => Err(format!("sanitize_url: {e:?}")),
    }
}

/// rtrim( $siteurl, '/' ).
fn trim_slashes(bytes: &[u8]) -> &[u8] {
    let end = bytes.iter().rposition(|b| *b != b'/').map_or(0, |i| i + 1);
    &bytes[..end]
}

fn esc_html(ctx: &mut Ctx, input: &[u8]) -> Vec<u8> {
    match wprs_formatting::escaping::esc_html(ctx, input) {
        Ok(value) => value.to_string_bytes(),
        Err(_) => input.to_vec(),
    }
}

fn esc_attr(ctx: &mut Ctx, input: &[u8]) -> Vec<u8> {
    match wprs_formatting::escaping::esc_attr(ctx, input) {
        Ok(value) => value.to_string_bytes(),
        Err(_) => input.to_vec(),
    }
}

/// `wp-includes/user.php::new_user_email_admin_notice()`.
pub(crate) fn new_user_email_admin_notice(
    ctx: &mut Ctx,
    pagenow: &[u8],
    has_updated: bool,
    user_id: i64,
) -> Result<Value> {
    if pagenow != b"profile.php" || !has_updated || user_id <= 0 {
        return Ok(text(b""));
    }
    let p = ctx.table_prefix();
    let raw = ctx
        .query_column(&format!(
            "SELECT meta_value FROM {p}usermeta WHERE user_id = {user_id} AND meta_key = '_new_email' ORDER BY umeta_id LIMIT 1"
        ))
        .map_err(|e| e.to_string())?
        .into_iter()
        .next();
    let Some(raw) = raw else {
        return Ok(text(b""));
    };
    let val = wprs_php::storage::decode_stored(&raw);
    if !val.to_bool() {
        return Ok(text(b""));
    }
    let newemail = match &val {
        Value::Array(arr) => arr
            .get(&key("newemail"))
            .map(Value::to_string_bytes)
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    let escaped = esc_html(ctx, &newemail);
    let mut html = b"<div class=\"notice notice-info\"><p>Your email address has not been updated yet. Please check your inbox at <code>".to_vec();
    html.extend_from_slice(&escaped);
    html.extend_from_slice(b"</code> for a confirmation email.</p></div>");
    Ok(Value::String(html))
}

/// `wp-includes/user.php::wp_user_request_action_description( $action_name )`.
pub(crate) fn wp_user_request_action_description(ctx: &mut Ctx, action_name: &[u8]) -> Vec<u8> {
    let default_desc: Vec<u8> = match action_name {
        b"export_personal_data" => b"Export Personal Data".to_vec(),
        b"remove_personal_data" => b"Erase Personal Data".to_vec(),
        other => [b"Confirm the \"".as_slice(), other, b"\" action"].concat(),
    };
    apply_filters(
        ctx,
        "user_request_action_description",
        Value::String(default_desc),
        &[text(action_name)],
    )
    .to_string_bytes()
}

fn request_object(request: &wprs_rest::UserRequest) -> Value {
    let mut props = PhpArray::new();
    props.insert(key("ID"), Value::Int(request.id));
    props.insert(key("user_id"), Value::Int(request.user_id));
    props.insert(key("email"), text(&request.email));
    props.insert(key("action_name"), text(&request.action_name));
    props.insert(key("status"), text(&request.status));
    Value::Object {
        class: "WP_User_Request".into(),
        properties: props,
    }
}

/// `wp-includes/user.php::wp_send_user_request( $request_id )`.
pub(crate) fn wp_send_user_request(ctx: &mut Ctx, request_id: i64) -> Result<Value> {
    let rest = |e: wprs_rest::RestError| e.to_string();
    let Some(request) = wprs_rest::get_user_request(ctx, request_id).map_err(rest)? else {
        return Ok(crate::user_auth::wp_error_value(
            "invalid_request",
            b"Invalid personal data request.",
        ));
    };
    let key_val = wprs_rest::wp_generate_user_request_key(ctx, request_id).map_err(rest)?;
    let description = wp_user_request_action_description(ctx, &request.action_name);
    let siteurl = option_bytes(ctx, "siteurl")?;
    let mut login_url = trim_slashes(&siteurl).to_vec();
    login_url.extend_from_slice(b"/wp-login.php");
    let mut confirm_url = login_url;
    confirm_url.extend_from_slice(b"?action=confirmaction&request_id=");
    confirm_url.extend_from_slice(request_id.to_string().as_bytes());
    confirm_url.extend_from_slice(b"&confirm_key=");
    confirm_url.extend_from_slice(&key_val);
    let confirm_url = sanitize_url(ctx, &confirm_url)?;
    let sitename = wp_specialchars_decode(&option_bytes(ctx, "blogname")?, Quotes::Both);
    let home = option_bytes(ctx, "home")?;
    let home_sanitized = sanitize_url(ctx, &home)?;

    let req_obj = request_object(&request);
    let mut email_data = PhpArray::new();
    email_data.insert(key("request"), req_obj);
    email_data.insert(key("email"), text(&request.email));
    email_data.insert(key("description"), text(&description));
    email_data.insert(key("confirm_url"), text(&confirm_url));
    email_data.insert(key("sitename"), text(&sitename));
    email_data.insert(key("siteurl"), text(&home));
    let email_data_val = Value::Array(email_data);

    let default_subject = [
        b"[".as_slice(),
        &sitename,
        b"] Confirm Action: ",
        &description,
    ]
    .concat();
    let subject = apply_filters(
        ctx,
        "user_request_action_email_subject",
        Value::String(default_subject),
        &[text(&sitename), email_data_val.clone()],
    )
    .to_string_bytes();

    let default_content = b"Howdy,\n\nA request has been made to perform the following action on your account:\n\n     ###DESCRIPTION###\n\nTo confirm this, please click on the following link:\n###CONFIRM_URL###\n\nYou can safely ignore and delete this email if you do not want to\ntake this action.\n\nRegards,\nAll at ###SITENAME###\n###SITEURL###".to_vec();
    let mut content = apply_filters(
        ctx,
        "user_request_action_email_content",
        Value::String(default_content),
        std::slice::from_ref(&email_data_val),
    )
    .to_string_bytes();
    for (needle, with) in [
        (b"###DESCRIPTION###".as_slice(), description.as_slice()),
        (b"###CONFIRM_URL###", &confirm_url),
        (b"###EMAIL###", &request.email),
        (b"###SITENAME###", &sitename),
        (b"###SITEURL###", &home_sanitized),
    ] {
        content = str_replace(&content, needle, with);
    }
    let headers = apply_filters(
        ctx,
        "user_request_action_email_headers",
        text(b""),
        &[
            text(&subject),
            text(&content),
            Value::Int(request_id),
            email_data_val,
        ],
    );
    let sent = wprs_mail::wp_mail(
        ctx,
        text(&request.email),
        text(&subject),
        text(&content),
        headers,
        Value::Array(PhpArray::new()),
    )
    .map_err(|e| e.to_string())?;
    if sent.to_bool() {
        Ok(Value::Bool(true))
    } else {
        Ok(crate::user_auth::wp_error_value(
            "privacy_email_error",
            b"Unable to send confirmation email.",
        ))
    }
}

/// `wp-includes/user.php::_wp_privacy_send_request_confirmation_notification( $request_id )`.
pub(crate) fn wp_privacy_send_request_confirmation_notification(
    ctx: &mut Ctx,
    request_id: i64,
) -> Result<Value> {
    let rest = |e: wprs_rest::RestError| e.to_string();
    let Some(request) = wprs_rest::get_user_request(ctx, request_id).map_err(rest)? else {
        return Ok(Value::Null);
    };
    if request.status != b"request-confirmed" {
        return Ok(Value::Null);
    }
    let p = ctx.table_prefix();
    let already = ctx
        .query_column(&format!(
            "SELECT meta_value FROM {p}postmeta WHERE post_id = {request_id} AND meta_key = '_wp_admin_notified' LIMIT 1"
        ))
        .map_err(|e| e.to_string())?
        .into_iter()
        .next()
        .is_some_and(|v| !v.is_empty() && v != b"0");
    if already {
        return Ok(Value::Null);
    }
    let siteurl = option_bytes(ctx, "siteurl")?;
    let admin_base = [trim_slashes(&siteurl), b"/wp-admin/"].concat();
    let manage_url = if request.action_name == b"export_personal_data" {
        [admin_base.as_slice(), b"export-personal-data.php"].concat()
    } else if request.action_name == b"remove_personal_data" {
        [admin_base.as_slice(), b"erase-personal-data.php"].concat()
    } else {
        Vec::new()
    };
    let description = wp_user_request_action_description(ctx, &request.action_name);
    let req_obj = request_object(&request);
    let admin_email_default = option_bytes(ctx, "admin_email")?;
    let admin_email = apply_filters(
        ctx,
        "user_request_confirmed_email_to",
        Value::String(admin_email_default),
        std::slice::from_ref(&req_obj),
    )
    .to_string_bytes();
    let sitename = wp_specialchars_decode(&option_bytes(ctx, "blogname")?, Quotes::Both);
    let home = option_bytes(ctx, "home")?;
    let manage_sanitized = sanitize_url(ctx, &manage_url)?;
    let home_sanitized = sanitize_url(ctx, &home)?;

    let mut email_data = PhpArray::new();
    email_data.insert(key("request"), req_obj);
    email_data.insert(key("user_email"), text(&request.email));
    email_data.insert(key("description"), text(&description));
    email_data.insert(key("manage_url"), text(&manage_url));
    email_data.insert(key("sitename"), text(&sitename));
    email_data.insert(key("siteurl"), text(&home));
    email_data.insert(key("admin_email"), text(&admin_email));
    let email_data_val = Value::Array(email_data);

    let default_subject = [
        b"[".as_slice(),
        &sitename,
        b"] Action Confirmed: ",
        &description,
    ]
    .concat();
    let subject = apply_filters(
        ctx,
        "user_request_confirmed_email_subject",
        Value::String(default_subject),
        &[text(&sitename), email_data_val.clone()],
    )
    .to_string_bytes();

    let default_content = b"Howdy,\n\nA user data privacy request has been confirmed on ###SITENAME###:\n\nUser: ###USER_EMAIL###\nRequest: ###DESCRIPTION###\n\nYou can view and manage these data privacy requests here:\n\n###MANAGE_URL###\n\nRegards,\nAll at ###SITENAME###\n###SITEURL###".to_vec();
    let content = apply_filters_deprecated(
        ctx,
        "user_confirmed_action_email_content",
        &[Value::String(default_content), email_data_val.clone()],
        b"5.8.0",
        b"user_request_confirmed_email_content",
        b"",
        false,
    );
    let mut content = apply_filters(
        ctx,
        "user_request_confirmed_email_content",
        content,
        std::slice::from_ref(&email_data_val),
    )
    .to_string_bytes();
    for (needle, with) in [
        (b"###SITENAME###".as_slice(), sitename.as_slice()),
        (b"###USER_EMAIL###", &request.email),
        (b"###DESCRIPTION###", &description),
        (b"###MANAGE_URL###", &manage_sanitized),
        (b"###SITEURL###", &home_sanitized),
    ] {
        content = str_replace(&content, needle, with);
    }
    let headers = apply_filters(
        ctx,
        "user_request_confirmed_email_headers",
        text(b""),
        &[
            text(&subject),
            text(&content),
            Value::Int(request_id),
            email_data_val,
        ],
    );
    let sent = wprs_mail::wp_mail(
        ctx,
        text(&admin_email),
        text(&subject),
        text(&content),
        headers,
        Value::Array(PhpArray::new()),
    )
    .map_err(|e| e.to_string())?;
    if sent.to_bool() {
        ctx.insert_row(
            "postmeta",
            &[
                ("post_id", Field::Int(request_id)),
                ("meta_key", Field::text(b"_wp_admin_notified")),
                ("meta_value", Field::text(b"1")),
            ],
        )
        .map_err(|e| format!("{e:?}"))?;
    }
    Ok(Value::Null)
}

/// `wp-includes/user.php::_wp_privacy_send_erasure_fulfillment_notification( $request_id )`.
pub(crate) fn wp_privacy_send_erasure_fulfillment_notification(
    ctx: &mut Ctx,
    request_id: i64,
) -> Result<Value> {
    let rest = |e: wprs_rest::RestError| e.to_string();
    let Some(request) = wprs_rest::get_user_request(ctx, request_id).map_err(rest)? else {
        return Ok(Value::Null);
    };
    if request.status != b"request-completed"
        || wprs_rest::user_request_user_notified(ctx, request_id).map_err(rest)?
    {
        return Ok(Value::Null);
    }
    let req_obj = request_object(&request);
    let user_email = apply_filters(
        ctx,
        "user_erasure_fulfillment_email_to",
        text(&request.email),
        std::slice::from_ref(&req_obj),
    )
    .to_string_bytes();
    let page_id = wprs_options::get(ctx, "wp_page_for_privacy_policy", None)
        .map_err(|e| format!("{e:?}"))?
        .to_int();
    let mut policy_url = Vec::new();
    if page_id != 0 {
        let p = ctx.table_prefix();
        let rows = ctx
            .query_rows(&format!(
                "SELECT * FROM {p}posts WHERE ID = {page_id} LIMIT 1"
            ))
            .map_err(|e| e.to_string())?;
        if let Some(row) = rows.first() {
            let status = row
                .iter()
                .find(|(k, _)| k == "post_status")
                .and_then(|(_, v)| v.as_deref())
                .unwrap_or_default();
            if status == b"publish" {
                policy_url =
                    wprs_feeds::content::get_permalink(ctx, row).map_err(|e| e.to_string())?;
            }
        }
    }
    let sitename = wp_specialchars_decode(&option_bytes(ctx, "blogname")?, Quotes::Both);
    let home = option_bytes(ctx, "home")?;
    let home_sanitized = sanitize_url(ctx, &home)?;

    let mut email_data = PhpArray::new();
    email_data.insert(key("request"), req_obj);
    email_data.insert(key("message_recipient"), text(&user_email));
    email_data.insert(key("privacy_policy_url"), text(&policy_url));
    email_data.insert(key("sitename"), text(&sitename));
    email_data.insert(key("siteurl"), text(&home));
    let email_data_val = Value::Array(email_data);

    let default_subject = [b"[".as_slice(), &sitename, b"] Erasure Request Fulfilled"].concat();
    let subject = apply_filters_deprecated(
        ctx,
        "user_erasure_complete_email_subject",
        &[
            Value::String(default_subject),
            text(&sitename),
            email_data_val.clone(),
        ],
        b"5.8.0",
        b"user_erasure_fulfillment_email_subject",
        b"",
        false,
    );
    let subject = apply_filters(
        ctx,
        "user_erasure_fulfillment_email_subject",
        subject,
        &[text(&sitename), email_data_val.clone()],
    )
    .to_string_bytes();

    let default_content = if policy_url.is_empty() {
        b"Howdy,\n\nYour request to erase your personal data on ###SITENAME### has been completed.\n\nIf you have any follow-up questions or concerns, please contact the site administrator.\n\nRegards,\nAll at ###SITENAME###\n###SITEURL###".to_vec()
    } else {
        b"Howdy,\n\nYour request to erase your personal data on ###SITENAME### has been completed.\n\nIf you have any follow-up questions or concerns, please contact the site administrator.\n\nFor more information, you can also read our privacy policy: ###PRIVACY_POLICY_URL###\n\nRegards,\nAll at ###SITENAME###\n###SITEURL###".to_vec()
    };
    let content = apply_filters_deprecated(
        ctx,
        "user_confirmed_action_email_content",
        &[Value::String(default_content), email_data_val.clone()],
        b"5.8.0",
        b"user_erasure_fulfillment_email_content",
        b"",
        false,
    );
    let mut content = apply_filters(
        ctx,
        "user_erasure_fulfillment_email_content",
        content,
        std::slice::from_ref(&email_data_val),
    )
    .to_string_bytes();
    for (needle, with) in [
        (b"###SITENAME###".as_slice(), sitename.as_slice()),
        (b"###PRIVACY_POLICY_URL###", &policy_url),
        (b"###SITEURL###", &home_sanitized),
    ] {
        content = str_replace(&content, needle, with);
    }
    let headers = apply_filters_deprecated(
        ctx,
        "user_erasure_complete_email_headers",
        &[
            text(b""),
            text(&subject),
            text(&content),
            Value::Int(request_id),
            email_data_val.clone(),
        ],
        b"5.8.0",
        b"user_erasure_fulfillment_email_headers",
        b"",
        false,
    );
    let headers = apply_filters(
        ctx,
        "user_erasure_fulfillment_email_headers",
        headers,
        &[
            text(&subject),
            text(&content),
            Value::Int(request_id),
            email_data_val,
        ],
    );
    let sent = wprs_mail::wp_mail(
        ctx,
        text(&user_email),
        text(&subject),
        text(&content),
        headers,
        Value::Array(PhpArray::new()),
    )
    .map_err(|e| e.to_string())?;
    if sent.to_bool() {
        wprs_rest::mark_user_request_user_notified(ctx, request_id).map_err(rest)?;
    }
    Ok(Value::Null)
}

/// `wp-includes/user.php::wp_user_personal_data_exporter( $email_address )`.
pub(crate) fn wp_user_personal_data_exporter(ctx: &mut Ctx, email: &[u8]) -> Result<Value> {
    let email = wprs_auth::pluggable::php_trim(email).to_vec();
    let p = ctx.table_prefix();
    let rows = ctx
        .query_rows(&format!(
            "SELECT * FROM {p}users WHERE user_email = '{}' LIMIT 1",
            String::from_utf8_lossy(&wprs_db::esc_sql(&email))
        ))
        .map_err(|e| e.to_string())?;
    let mut out = PhpArray::new();
    let Some(user) = rows.first() else {
        out.insert(key("data"), Value::Array(PhpArray::new()));
        out.insert(key("done"), Value::Bool(true));
        return Ok(Value::Array(out));
    };
    let field = |name: &str| {
        user.iter()
            .find(|(k, _)| k == name)
            .and_then(|(_, v)| v.clone())
            .unwrap_or_default()
    };
    let id_bytes = field("ID");
    let id = Value::String(id_bytes.clone()).to_int();
    let meta = |ctx: &mut Ctx, meta_key: &str| -> Result<Vec<u8>> {
        Ok(ctx
            .query_column(&format!(
                "SELECT meta_value FROM {p}usermeta WHERE user_id = {id} AND meta_key = '{meta_key}' ORDER BY umeta_id LIMIT 1"
            ))
            .map_err(|e| e.to_string())?
            .into_iter()
            .next()
            .unwrap_or_default())
    };
    let props = [
        ("ID", "User ID"),
        ("user_login", "User Login Name"),
        ("user_nicename", "User Nice Name"),
        ("user_email", "User Email"),
        ("user_url", "User URL"),
        ("user_registered", "User Registration Date"),
        ("display_name", "User Display Name"),
        ("nickname", "User Nickname"),
        ("first_name", "User First Name"),
        ("last_name", "User Last Name"),
        ("description", "User Description"),
    ];
    let mut user_data = PhpArray::new();
    let mut idx = 0i64;
    for (col, label) in props {
        let val = if matches!(col, "nickname" | "first_name" | "last_name" | "description") {
            meta(ctx, col)?
        } else {
            field(col)
        };
        if !val.is_empty() && val != b"0" {
            let mut entry = PhpArray::new();
            entry.insert(key("name"), text(label.as_bytes()));
            entry.insert(key("value"), Value::String(val));
            user_data.insert(Key::Int(idx), Value::Array(entry));
            idx += 1;
        }
    }
    let mut reserved_arr = PhpArray::new();
    for (i, (_, label)) in props.iter().enumerate() {
        reserved_arr.insert(Key::Int(i as i64), text(label.as_bytes()));
    }
    let mut user_props = PhpArray::new();
    user_props.insert(key("ID"), Value::Int(id));
    let user_obj = Value::Object {
        class: "WP_User".into(),
        properties: user_props,
    };
    let extra = apply_filters(
        ctx,
        "wp_privacy_additional_user_profile_data",
        Value::Array(PhpArray::new()),
        &[user_obj, Value::Array(reserved_arr)],
    );
    if let Value::Array(extra_arr) = extra {
        for (_, item) in extra_arr.iter() {
            if let Value::Array(entry) = item {
                let name = entry
                    .get(&key("name"))
                    .map(Value::to_string_bytes)
                    .unwrap_or_default();
                let is_reserved = props.iter().any(|(_, label)| label.as_bytes() == name);
                if !is_reserved {
                    user_data.insert(Key::Int(idx), Value::Array(entry.clone()));
                    idx += 1;
                }
            }
        }
    }
    let mut group = PhpArray::new();
    group.insert(key("group_id"), text(b"user"));
    group.insert(key("group_label"), text(b"User"));
    group.insert(
        key("group_description"),
        text(b"User&#8217;s profile data."),
    );
    group.insert(key("item_id"), text(format!("user-{id}").as_bytes()));
    group.insert(key("data"), Value::Array(user_data));

    let mut groups = PhpArray::new();
    groups.insert(Key::Int(0), Value::Array(group));
    out.insert(key("data"), Value::Array(groups));
    out.insert(key("done"), Value::Bool(true));
    Ok(Value::Array(out))
}

/// `wp-includes/user.php::wp_dropdown_users( $args )` (with `echo => false`).
pub(crate) fn wp_dropdown_users(ctx: &mut Ctx, args: &Value) -> Result<Value> {
    let mut parsed = PhpArray::new();
    let defaults: &[(&str, Value)] = &[
        ("show_option_all", text(b"")),
        ("show_option_none", text(b"")),
        ("hide_if_only_one_author", text(b"")),
        ("orderby", text(b"display_name")),
        ("order", text(b"ASC")),
        ("include", text(b"")),
        ("exclude", text(b"")),
        ("multi", Value::Bool(false)),
        ("show", text(b"display_name")),
        ("echo", Value::Bool(true)),
        ("selected", Value::Int(0)),
        ("include_selected", Value::Bool(false)),
        ("name", text(b"user")),
        ("id", text(b"")),
        ("class", text(b"")),
        ("option_none_value", Value::Int(-1)),
    ];
    for (k, v) in defaults {
        parsed.insert(key(k), v.clone());
    }
    if let Value::Array(arr) = args {
        for (k, v) in arr.iter() {
            parsed.insert(k.clone(), v.clone());
        }
    }
    let get = |name: &str| parsed.get(&key(name)).cloned().unwrap_or(Value::Null);
    let mut query_args = PhpArray::new();
    for k in ["include", "exclude", "orderby", "order", "number"] {
        if let Some(v) = parsed.get(&key(k)) {
            query_args.insert(key(k), v.clone());
        }
    }
    query_args.insert(key("fields"), text(b"ID"));
    let filtered_query = apply_filters(
        ctx,
        "wp_dropdown_users_args",
        Value::Array(query_args),
        &[Value::Array(parsed.clone())],
    );
    // The dropdown only needs the IDs: a `fields` array (ID, user_login and the
    // shown column) is queried as `ID` and the rows are read back below.
    let filtered_query = match filtered_query {
        Value::Array(mut arr) => {
            if matches!(arr.get(&key("fields")), Some(Value::Array(_))) {
                arr.insert(key("fields"), text(b"ID"));
            }
            Value::Array(arr)
        }
        other => other,
    };
    let users_val =
        wprs_rest::user_api::get_users(ctx, &filtered_query).map_err(|e| e.to_string())?;
    let mut user_ids: Vec<i64> = match users_val {
        Value::Array(arr) => arr.iter().map(|(_, v)| v.to_int()).collect(),
        _ => Vec::new(),
    };
    let hide_one = get("hide_if_only_one_author").to_bool();
    let mut output = Vec::new();
    if !user_ids.is_empty() && (!hide_one || user_ids.len() > 1) {
        let name_raw = get("name").to_string_bytes();
        let name = esc_attr(ctx, &name_raw);
        let id_raw = get("id").to_string_bytes();
        let multi = get("multi").to_bool();
        let id_attr = if multi && id_raw.is_empty() {
            Vec::new()
        } else if !id_raw.is_empty() && id_raw != b"0" {
            let escaped_id = esc_attr(ctx, &id_raw);
            [b" id='".as_slice(), &escaped_id, b"'"].concat()
        } else {
            [b" id='".as_slice(), &name, b"'"].concat()
        };
        let class_raw = get("class").to_string_bytes();
        output.extend_from_slice(b"<select name='");
        output.extend_from_slice(&name);
        output.push(b'\'');
        output.extend_from_slice(&id_attr);
        output.extend_from_slice(b" class='");
        output.extend_from_slice(&class_raw);
        output.extend_from_slice(b"'>\n");

        let show_all = get("show_option_all").to_string_bytes();
        if !show_all.is_empty() && show_all != b"0" {
            output.extend_from_slice(b"\t<option value='0'>");
            output.extend_from_slice(&show_all);
            output.extend_from_slice(b"</option>\n");
        }
        let show_none = get("show_option_none").to_string_bytes();
        let selected = get("selected").to_string_bytes();
        if !show_none.is_empty() && show_none != b"0" {
            let none_val = get("option_none_value").to_string_bytes();
            let sel = if none_val == selected {
                b" selected='selected'".as_slice()
            } else {
                b""
            };
            let esc_none = esc_attr(ctx, &none_val);
            output.extend_from_slice(b"\t<option value='");
            output.extend_from_slice(&esc_none);
            output.push(b'\'');
            output.extend_from_slice(sel);
            output.push(b'>');
            output.extend_from_slice(&show_none);
            output.extend_from_slice(b"</option>\n");
        }
        let selected_int = get("selected").to_int();
        if get("include_selected").to_bool()
            && selected_int > 0
            && !user_ids.contains(&selected_int)
        {
            let p = ctx.table_prefix();
            if !ctx
                .query_column(&format!(
                    "SELECT ID FROM {p}users WHERE ID = {selected_int}"
                ))
                .map_err(|e| e.to_string())?
                .is_empty()
            {
                user_ids.push(selected_int);
            }
        }
        let show = get("show").to_string_bytes();
        let p = ctx.table_prefix();
        for uid in user_ids {
            let rows = ctx
                .query_rows(&format!(
                    "SELECT user_login, display_name, user_nicename, user_email FROM {p}users WHERE ID = {uid} LIMIT 1"
                ))
                .map_err(|e| e.to_string())?;
            let Some(row) = rows.first() else {
                continue;
            };
            let col = |c: &str| {
                row.iter()
                    .find(|(k, _)| k == c)
                    .and_then(|(_, v)| v.clone())
                    .unwrap_or_default()
            };
            let login = col("user_login");
            let disp = col("display_name");
            let display = if show == b"display_name_with_login" {
                [disp.as_slice(), b" (", &login, b")"].concat()
            } else {
                let candidate = match show.as_slice() {
                    b"user_login" => login.clone(),
                    b"user_nicename" => col("user_nicename"),
                    b"user_email" => col("user_email"),
                    _ => disp,
                };
                if !candidate.is_empty() && candidate != b"0" {
                    candidate
                } else {
                    [b"(".as_slice(), &login, b")"].concat()
                }
            };
            let uid_bytes = uid.to_string().into_bytes();
            let sel = if uid_bytes == selected {
                b" selected='selected'".as_slice()
            } else {
                b""
            };
            let esc_disp = esc_html(ctx, &display);
            output.extend_from_slice(b"\t<option value='");
            output.extend_from_slice(&uid_bytes);
            output.push(b'\'');
            output.extend_from_slice(sel);
            output.push(b'>');
            output.extend_from_slice(&esc_disp);
            output.extend_from_slice(b"</option>\n");
        }
        output.extend_from_slice(b"</select>");
    }
    Ok(apply_filters(
        ctx,
        "wp_dropdown_users",
        Value::String(output),
        &[],
    ))
}
