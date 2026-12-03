//! wp-admin/export-personal-data.php and erase-personal-data.php (Tools >
//! Export/Erase Personal Data): the requests lists
//! (WP_Privacy_Data_Export_Requests_List_Table and
//! WP_Privacy_Data_Removal_Requests_List_Table) and their "Add Data
//! Export/Erasure Request" forms, whose POST creates a user_request and,
//! with the confirmation box checked, sends wp_send_user_request()'s email.
//! Bulk actions, row actions, the email retry and the erasure screen refuse.
use super::list_table::{self, Column, Sort};
use super::options::{Request, unslash};
use super::page::{self, Admin, esc_attr, esc_html, esc_url, lossy};
use super::routes::Screen;
use super::{Result, require_unhooked, unsupported};
use crate::{Ctx, login};
use wprs_feeds::Response;
use wprs_php::{Key, Value};
use wprs_query::{QueryContext as _, Row};

/// What differs between the export and the erasure screen.
#[derive(Clone, Copy)]
pub(crate) struct Kind {
    pub export: bool,
    /// The screen file, e.g. "export-personal-data.php".
    pub page: &'static str,
    /// The screen ID, e.g. "export-personal-data".
    pub screen: &'static str,
    /// The request type (post_name), e.g. "export_personal_data".
    pub request_type: &'static str,
    /// "export" / "erase" in the table headings and nonces.
    pub noun: &'static str,
}

pub(crate) const EXPORT: Kind = Kind {
    export: true,
    page: "export-personal-data.php",
    screen: "export-personal-data",
    request_type: "export_personal_data",
    noun: "export",
};

pub(crate) const ERASE: Kind = Kind {
    export: false,
    page: "erase-personal-data.php",
    screen: "erase-personal-data",
    request_type: "remove_personal_data",
    noun: "erase",
};
const PRIMARY: &str = "email";

/// The $_REQUEST names the screen and its table read; others refuse.
const KNOWN: &[&str] = &[
    "action",
    "action2",
    "_wpnonce",
    "_wp_http_referer",
    "username_or_email_for_privacy_request",
    "send_confirmation_email",
    "type_of_action",
    "submit",
    "request_id",
    "privacy_action_email_retry",
    "filter-status",
];

fn field(row: &Row, name: &str) -> Vec<u8> {
    wprs_feeds::content::field(row, name)
}

fn int(value: &[u8]) -> i64 {
    Value::String(value.to_vec()).to_int()
}

fn columns() -> Vec<Column> {
    vec![
        Column {
            key: "cb",
            label: "<input type=\"checkbox\" />",
            sort: None,
        },
        Column {
            key: "email",
            label: "Requester",
            sort: Some(Sort {
                orderby: "requester",
                abbr: "",
                text: "",
                initial: "",
            }),
        },
        Column {
            key: "status",
            label: "Status",
            sort: None,
        },
        Column {
            key: "created_timestamp",
            label: "Requested",
            sort: Some(Sort {
                orderby: "requested",
                abbr: "",
                text: "",
                initial: "",
            }),
        },
        Column {
            key: "next_steps",
            label: "Next steps",
            sort: None,
        },
    ]
}

/// _wp_privacy_statuses() with the registered post statuses' labels and
/// label_count forms.
const STATUSES: &[(&str, &str)] = &[
    ("request-pending", "Pending"),
    ("request-confirmed", "Confirmed"),
    ("request-failed", "Failed"),
    ("request-completed", "Completed"),
];

/// human_time_diff( $from, $to ) for the English plural forms.
fn human_time_diff(from: i64, to: i64) -> String {
    let diff = (to - from).abs();
    let unit = |n: i64, one: &str, many: &str| {
        let n = n.max(1);
        format!("{n} {}", if n == 1 { one } else { many })
    };
    // PHP round() of the quotient (half away from zero).
    let round = |value: i64, by: i64| (value as f64 / by as f64).round() as i64;
    if diff < 60 {
        unit(diff, "second", "seconds")
    } else if diff < 3600 {
        unit(round(diff, 60), "min", "mins")
    } else if diff < 86_400 {
        unit(round(diff, 3600), "hour", "hours")
    } else if diff < 604_800 {
        unit(round(diff, 86_400), "day", "days")
    } else if diff < 2_592_000 {
        unit(round(diff, 604_800), "week", "weeks")
    } else if diff < 31_536_000 {
        unit(round(diff, 2_592_000), "month", "months")
    } else {
        unit(round(diff, 31_536_000), "year", "years")
    }
}

/// get_timestamp_as_date(): "%s ago" within a day; "%1$s at %2$s" otherwise.
fn timestamp_as_date(ctx: &mut Ctx, timestamp: i64) -> Result<String> {
    if timestamp == 0 {
        return Ok(String::new());
    }
    require_unhooked(ctx, "human_time_diff")?;
    let now = wprs_auth::cookie::AuthContext::now(ctx);
    let diff = now - timestamp;
    if (0..86_400).contains(&diff) {
        return Ok(format!("{} ago", human_time_diff(timestamp, now)));
    }
    // date_i18n( $format, $timestamp ): an explicit timestamp is taken as
    // already offset, so it is formatted as UTC.
    require_unhooked(ctx, "date_i18n")?;
    let when = chrono::DateTime::from_timestamp(timestamp, 0)
        .ok_or("timestamp out of range")?
        .fixed_offset();
    let date = wprs_theme::date::format(ctx, &when, "Y/m/d").map_err(|e| format!("{e:?}"))?;
    let time = wprs_theme::date::format(ctx, &when, "g:i a").map_err(|e| format!("{e:?}"))?;
    Ok(format!("{date} at {time}"))
}

/// The settings errors this request added (add_settings_error), printed by
/// settings_errors().
struct Notice {
    code: &'static str,
    message: String,
    kind: &'static str,
}

fn settings_errors(ctx: &mut Ctx, notices: &[Notice]) -> Result<String> {
    let mut out = String::new();
    for notice in notices {
        let kind = format!("notice-{}", notice.kind);
        let code = esc_attr(ctx, notice.code.as_bytes())?;
        out.push_str(&format!(
            "<div id='setting-error-{code}' class='notice {kind} settings-error is-dismissible'> \n<p><strong>{}</strong></p></div> \n",
            notice.message
        ));
    }
    Ok(out)
}

/// _wp_personal_data_handle_actions() for the add-request form.
fn handle_actions(ctx: &mut Ctx, admin: &Admin, request: &Request) -> Result<Vec<Notice>> {
    let mut notices = Vec::new();
    if let Some(retry) = request
        .post
        .get(&Key::from_bytes(b"privacy_action_email_retry".to_vec()))
    {
        // check_admin_referer( 'bulk-privacy_requests' ), then
        // _wp_privacy_resend_request() for the first key.
        if let Some(_response) = super::terms::check_admin_referer(
            ctx,
            admin,
            request,
            "bulk-privacy_requests",
            "_wpnonce",
        )? {
            return unsupported("the privacy request nonce failure page");
        }
        let id = match retry {
            Value::Array(list) => match list.iter().next() {
                Some((Key::Int(id), _)) => id.abs(),
                Some((Key::String(id), _)) => int(id).abs(),
                None => 0,
            },
            _ => 0,
        };
        let rest = |e: wprs_rest::RestError| e.to_string();
        let message = if wprs_rest::get_user_request(ctx, id)
            .map_err(rest)?
            .is_none()
        {
            ("Invalid personal data request.", "error")
        } else if wp_send_user_request(ctx, id)? {
            ("Confirmation request sent again successfully.", "success")
        } else {
            (
                "Unable to send personal data export confirmation email.",
                "error",
            )
        };
        notices.push(Notice {
            code: "privacy_action_email_retry",
            message: message.0.into(),
            kind: message.1,
        });
        return Ok(notices);
    }
    let action = match request.post.get(&Key::from_bytes(b"action".to_vec())) {
        Some(Value::String(a)) => a.clone(),
        None => return Ok(notices),
        Some(_) => return unsupported("array privacy actions"),
    };
    if action != b"add_export_personal_data_request"
        && action != b"add_remove_personal_data_request"
    {
        return Ok(notices);
    }
    // check_admin_referer( 'personal-data-request' ).
    if let Some(_response) =
        super::terms::check_admin_referer(ctx, admin, request, "personal-data-request", "_wpnonce")?
    {
        return unsupported("the privacy request nonce failure page");
    }
    let text = |name: &str| -> Result<Option<Vec<u8>>> {
        match request.post.get(&Key::from_bytes(name.as_bytes().to_vec())) {
            Some(Value::String(v)) => Ok(Some(v.clone())),
            None => Ok(None),
            Some(_) => unsupported(&format!("array {name} values")),
        }
    };
    let (Some(action_type), Some(who)) = (
        text("type_of_action")?,
        text("username_or_email_for_privacy_request")?,
    ) else {
        return unsupported("privacy requests without their fields");
    };
    let sanitize = |ctx: &mut Ctx, value: &[u8]| -> Result<Vec<u8>> {
        match wprs_formatting::text::sanitize_text_field(ctx, Value::String(unslash(value))) {
            Ok(Value::String(v)) => Ok(v),
            Ok(_) => unsupported("non-string sanitize_text_field result"),
            Err(error) => Err(format!("sanitize_text_field: {error:?}")),
        }
    };
    let action_type = sanitize(ctx, &action_type)?;
    let who = sanitize(ctx, &who)?;
    let confirmed = text("send_confirmation_email")?.is_none();
    if !wprs_rest::REQUEST_TYPES.contains(&action_type.as_slice()) {
        return unsupported("the invalid personal data action error");
    }
    let email = if wprs_formatting::email::is_email(ctx, &who).to_bool() {
        who
    } else {
        let p = ctx.table_prefix();
        let found = ctx
            .query_column(&format!(
                "SELECT user_email FROM {p}users WHERE user_login = '{}' LIMIT 1",
                lossy(&wprs_db::esc_sql(&who))
            ))
            .map_err(|e| e.to_string())?;
        match found.into_iter().next() {
            Some(email) => email,
            None => {
                notices.push(Notice {
                    code: "username_or_email_for_privacy_request",
                    message: "Unable to add this request. A valid email address or username must be supplied.".into(),
                    kind: "error",
                });
                return Ok(notices);
            }
        }
    };
    if email.is_empty() {
        return Ok(notices);
    }
    // wp_create_user_request(): sanitize_email() and sanitize_key().
    let email = match wprs_formatting::email::sanitize_email(ctx, &email) {
        Value::String(email) => email,
        _ => return unsupported("non-string sanitize_email result"),
    };
    let rest = |e: wprs_rest::RestError| e.to_string();
    match wprs_rest::wp_create_user_request(ctx, &email, &action_type, confirmed).map_err(rest)? {
        Err(message) => notices.push(Notice {
            code: "username_or_email_for_privacy_request",
            message: message.into(),
            kind: "error",
        }),
        Ok(id) => {
            let message = if confirmed {
                "Request added successfully."
            } else {
                let _ = wp_send_user_request(ctx, id)?;
                "Confirmation request initiated successfully."
            };
            notices.push(Notice {
                code: "username_or_email_for_privacy_request",
                message: message.into(),
                kind: "success",
            });
        }
    }
    Ok(notices)
}

/// user.php::wp_send_user_request( $request_id ).
fn wp_send_user_request(ctx: &mut Ctx, id: i64) -> Result<bool> {
    use wprs_mail::notify::{Quotes, wp_specialchars_decode};
    for hook in [
        "user_request_action_email_subject",
        "user_request_action_email_content",
        "user_request_action_email_headers",
        "user_request_action_description",
    ] {
        require_unhooked(ctx, hook)?;
    }
    let rest = |e: wprs_rest::RestError| e.to_string();
    let Some(request) = wprs_rest::get_user_request(ctx, id).map_err(rest)? else {
        return unsupported("sending a missing privacy request");
    };
    // switch_to_user_locale( $request->user_id ) or the site locale.
    if request.user_id != 0 {
        let p = ctx.table_prefix();
        let locale = ctx
            .query_column(&format!(
                "SELECT meta_value FROM {p}usermeta WHERE user_id = {} AND meta_key = 'locale' LIMIT 1",
                request.user_id
            ))
            .map_err(|e| e.to_string())?
            .into_iter()
            .next()
            .unwrap_or_default();
        if !locale.is_empty() && locale != b"en_US" {
            return unsupported("privacy request emails in a user locale");
        }
    }
    let key = wprs_rest::wp_generate_user_request_key(ctx, id).map_err(rest)?;
    let description: &[u8] = if request.action_name == b"export_personal_data" {
        b"Export Personal Data"
    } else {
        b"Erase Personal Data"
    };
    let login_url = login::wp_login_url(ctx)?;
    let confirm_url = super::terms::add_args(
        ctx,
        &[
            ("action", Value::String(b"confirmaction".to_vec())),
            ("request_id", Value::Int(id)),
            ("confirm_key", Value::String(key)),
        ],
        &login_url,
    )?;
    let sanitize_url = |ctx: &mut Ctx, url: &[u8]| -> Result<Vec<u8>> {
        match wprs_formatting::url::sanitize_url(ctx, Value::String(url.to_vec()), Value::Null) {
            Ok(Value::String(url)) => Ok(url),
            Ok(_) => unsupported("non-string sanitize_url result"),
            Err(error) => Err(format!("sanitize_url: {error:?}")),
        }
    };
    let confirm_url = sanitize_url(ctx, &confirm_url)?;
    let sitename = wp_specialchars_decode(&page::option_bytes(ctx, "blogname")?, Quotes::Both);
    let home = login::home_url(ctx, "")?;
    let home = sanitize_url(ctx, &home)?;
    let subject = [
        b"[".as_slice(),
        &sitename,
        b"] Confirm Action: ",
        description,
    ]
    .concat();
    let mut content = b"Howdy,\n\nA request has been made to perform the following action on your account:\n\n     ###DESCRIPTION###\n\nTo confirm this, please click on the following link:\n###CONFIRM_URL###\n\nYou can safely ignore and delete this email if you do not want to\ntake this action.\n\nRegards,\nAll at ###SITENAME###\n###SITEURL###".to_vec();
    for (needle, with) in [
        (b"###DESCRIPTION###".as_slice(), description),
        (b"###CONFIRM_URL###", &confirm_url),
        (b"###EMAIL###", &request.email),
        (b"###SITENAME###", &sitename),
        (b"###SITEURL###", &home),
    ] {
        content = str_replace(&content, needle, with);
    }
    let sent = wprs_mail::wp_mail(
        ctx,
        Value::String(request.email.clone()),
        Value::String(subject),
        Value::String(content),
        Value::String(Vec::new()),
        Value::Array(wprs_php::PhpArray::new()),
    )
    .map_err(|e| e.to_string())?;
    Ok(sent.to_bool())
}

/// WP_Privacy_Requests_Table::process_bulk_action().
fn process_bulk_action(
    ctx: &mut Ctx,
    admin: &Admin,
    request: &Request,
    notices: &mut Vec<Notice>,
) -> Result<()> {
    // current_action().
    let action = match request.request_value("action") {
        Some(Value::String(a)) if a != b"-1" => a,
        Some(Value::String(_)) | None => Vec::new(),
        Some(_) => return unsupported("array privacy request actions"),
    };
    // wp_parse_id_list( wp_unslash( $_REQUEST['request_id'] ) ).
    let mut ids: Vec<i64> = Vec::new();
    match request.request_value("request_id") {
        None => {}
        Some(Value::Array(list)) => {
            for (_, value) in list.iter() {
                let id = value.to_int().abs();
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
        Some(Value::String(list)) => {
            for part in list.split(|b| matches!(b, b',' | b' ' | b'\t' | b'\n' | b'\r')) {
                if part.is_empty() {
                    continue;
                }
                let id = int(part).abs();
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
        Some(_) => return unsupported("privacy request ids"),
    }
    if ids.is_empty() {
        return Ok(());
    }
    if let Some(_response) =
        super::terms::check_admin_referer(ctx, admin, request, "bulk-privacy_requests", "_wpnonce")?
    {
        return unsupported("the privacy bulk action nonce failure page");
    }
    let plural = |n: i64, one: &str, many: &str| {
        if n == 1 {
            one.replace("%d", &n.to_string())
        } else {
            many.replace("%d", &n.to_string())
        }
    };
    let rest = |e: wprs_rest::RestError| e.to_string();
    match action.as_slice() {
        b"resend" => {
            let (mut count, mut failures) = (0, 0);
            for id in ids {
                // _wp_privacy_resend_request(): a user_request, then
                // wp_send_user_request().
                if wprs_rest::get_user_request(ctx, id)
                    .map_err(rest)?
                    .is_some()
                    && wp_send_user_request(ctx, id)?
                {
                    count += 1;
                } else {
                    failures += 1;
                }
            }
            if failures != 0 {
                notices.push(Notice {
                    code: "bulk_action",
                    message: plural(
                        failures,
                        "%d confirmation request failed to resend.",
                        "%d confirmation requests failed to resend.",
                    ),
                    kind: "error",
                });
            }
            if count != 0 {
                notices.push(Notice {
                    code: "bulk_action",
                    message: plural(
                        count,
                        "%d confirmation request re-sent successfully.",
                        "%d confirmation requests re-sent successfully.",
                    ),
                    kind: "success",
                });
            }
        }
        b"complete" => {
            let mut count = 0;
            for id in ids {
                if wprs_rest::wp_privacy_completed_request(ctx, id).map_err(rest)? {
                    count += 1;
                }
            }
            notices.push(Notice {
                code: "bulk_action",
                message: plural(
                    count,
                    "%d request marked as complete.",
                    "%d requests marked as complete.",
                ),
                kind: "success",
            });
        }
        b"delete" => {
            let (mut count, mut failures) = (0, 0);
            for id in ids {
                if wprs_rest::wp_delete_user_request(ctx, id).map_err(rest)? {
                    count += 1;
                } else {
                    failures += 1;
                }
            }
            if failures != 0 {
                notices.push(Notice {
                    code: "bulk_action",
                    message: plural(
                        failures,
                        "%d request failed to delete.",
                        "%d requests failed to delete.",
                    ),
                    kind: "error",
                });
            }
            if count != 0 {
                notices.push(Notice {
                    code: "bulk_action",
                    message: plural(
                        count,
                        "%d request deleted successfully.",
                        "%d requests deleted successfully.",
                    ),
                    kind: "success",
                });
            }
        }
        _ => {}
    }
    Ok(())
}

fn str_replace(text: &[u8], needle: &[u8], with: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        if text[i..].starts_with(needle) {
            out.extend_from_slice(with);
            i += needle.len();
        } else {
            out.push(text[i]);
            i += 1;
        }
    }
    out
}

fn help(admin: &mut Admin, policy_guide: &str, k: Kind) {
    if !k.export {
        return help_erase(admin, policy_guide);
    }
    admin.screen.add_help((
        "overview".into(),
        "Overview".into(),
        "<p>This screen is where you manage requests for an export of personal data.</p><p>Privacy Laws around the world require businesses and online services to provide an export of some of the data they collect about an individual, and to deliver that export on request. The rights those laws enshrine are sometimes called the \"Right of Data Portability\". It allows individuals to obtain and reuse their personal data for their own purposes across different services. It allows them to move, copy or transfer personal data easily from one IT environment to another.</p><p>The tool associates data stored in WordPress with a supplied email address, including profile data and comments.</p><p><strong>Note: Since this tool only gathers data from WordPress and participating plugins, you may need to do more to comply with export requests. For example, you should also send the requester some of the data collected from or stored with the 3rd party services your organization uses.</strong></p>".into(),
    ));
    admin.screen.add_help((
        "default-data".into(),
        "Default Data".into(),
        "<p>WordPress collects (but <em>never</em> publishes) a limited amount of data from registered users who have logged in to the site. Generally, these users are people who contribute to the site in some way -- content, store management, and so on. With rare exceptions, these users do not include occasional visitors who might have registered to comment on articles or buy products. The data WordPress retains can include:</p><p><strong>Profile Information</strong> &mdash; user email address, username, display name, nickname, first name, last name, description/bio, and registration date.</p><p><strong>Community Events Location</strong> &mdash; The IP Address of the user, which populates the Upcoming Community Events dashboard widget with relevant information.</p><p><strong>Session Tokens</strong> &mdash; User login information, IP Addresses, Expiration Date, User Agent (Browser/OS), and Last Login.</p><p><strong>Comments</strong> &mdash; For user comments, Email Address, IP Address, User Agent (Browser/OS), Date/Time, Comment Content, and Content URL.</p><p><strong>Media</strong> &mdash; A list of URLs for media files the user uploads.</p>".into(),
    ));
    admin.screen.add_help((
        "plugin-data".into(),
        "Plugin Data".into(),
        format!("<p>Many plugins may collect or store personal data either in the WordPress database or remotely. Any Export Personal Data request should include data from plugins as well.</p><p>If you are not sure, check the plugin documentation or contact the plugin author to see if the plugin collects data and if it supports the Data Exporter tool. This information may be available in the <a href=\"{policy_guide}\">Privacy Policy Guide</a>.</p><p>If you are a plugin author, you can learn more about <a href=\"https://developer.wordpress.org/plugins/privacy/adding-the-personal-data-exporter-to-your-plugin/\">how to add the Personal Data Exporter to a plugin</a>.</p>"),
    ));
    admin.screen.set_help_sidebar("<p><strong>For more information:</strong></p><p><a href=\"https://wordpress.org/documentation/article/tools-export-personal-data-screen/\">Documentation on Export Personal Data</a></p><p><a href=\"https://wordpress.org/support/forums/\">Support forums</a></p>".into());
}

fn help_erase(admin: &mut Admin, policy_guide: &str) {
    admin.screen.add_help((
        "overview".into(),
        "Overview".into(),
        "<p>This screen is where you manage requests to erase personal data.</p><p>Privacy Laws around the world require businesses and online services to delete, anonymize, or forget the data they collect about an individual. The rights those laws enshrine are sometimes called the \"Right to be Forgotten\".</p><p>The tool associates data stored in WordPress with a supplied email address, including profile data and comments.</p><p><strong>Note: As this tool only gathers data from WordPress and participating plugins, you may need to do more to comply with erasure requests. For example, you are also responsible for ensuring that data collected by or stored with the 3rd party services your organization uses gets deleted.</strong></p>".into(),
    ));
    admin.screen.add_help((
        "default-data".into(),
        "Default Data".into(),
        "<p>WordPress collects (but <em>never</em> publishes) a limited amount of data from logged-in users but then deletes it or anonymizes it. That data can include:</p><p><strong>Profile Information</strong> &mdash; user email address, username, display name, nickname, first name, last name, description/bio, and registration date.</p><p><strong>Community Events Location</strong> &mdash; The IP Address of the user which is used for the Upcoming Community Events shown in the dashboard widget.</p><p><strong>Session Tokens</strong> &mdash; User login information, IP Addresses, Expiration Date, User Agent (Browser/OS), and Last Login.</p><p><strong>Comments</strong> &mdash; WordPress does not delete comments. The software does anonymize (but, again, <em>never</em> publishes) the associated Email Address, IP Address, and User Agent (Browser/OS).</p><p><strong>Media</strong> &mdash; A list of URLs for all media file uploads made by the user.</p>".into(),
    ));
    admin.screen.add_help((
        "plugin-data".into(),
        "Plugin Data".into(),
        format!("<p>Many plugins may collect or store personal data either in the WordPress database or remotely. Any Erase Personal Data request should delete data from plugins as well.</p><p>If you are not sure, check the plugin documentation or contact the plugin author to see if the plugin collects data and if it supports the Data Eraser tool. This information may be available in the <a href=\"{policy_guide}\">Privacy Policy Guide</a>.</p><p>If you are a plugin author, you can learn more about <a href=\"https://developer.wordpress.org/plugins/privacy/adding-the-personal-data-eraser-to-your-plugin/\">how to add the Personal Data Eraser to a plugin</a>.</p>"),
    ));
    admin.screen.set_help_sidebar("<p><strong>For more information:</strong></p><p><a href=\"https://wordpress.org/documentation/article/tools-erase-personal-data-screen/\">Documentation on Erase Personal Data</a></p><p><a href=\"https://wordpress.org/support/forums/\">Support forums</a></p>".into());
}

/// The export requests (prepare_items without search, sorting, filters or
/// paging arguments): newest first.
fn requests(ctx: &mut Ctx, per_page: i64, k: Kind, filter: &str) -> Result<(Vec<Row>, i64)> {
    let t = k.request_type;
    let p = ctx.table_prefix();
    let statuses = if filter.is_empty() {
        "'request-pending', 'request-confirmed', 'request-failed', 'request-completed'".to_string()
    } else {
        format!("'{filter}'")
    };
    let total = ctx
        .query_column(&format!(
            "SELECT COUNT(*) FROM {p}posts WHERE post_type = 'user_request' AND post_name IN ('{t}') AND post_status IN ({statuses})"
        ))
        .map_err(|e| e.to_string())?
        .first()
        .map_or(0, |n| int(n));
    let rows = ctx
        .query_rows(&format!(
            "SELECT * FROM {p}posts WHERE post_type = 'user_request' AND post_name IN ('{t}') AND post_status IN ({statuses}) ORDER BY post_date DESC LIMIT 0, {per_page}"
        ))
        .map_err(|e| e.to_string())?;
    Ok((rows, total))
}

/// get_request_counts() by status.
fn counts(ctx: &mut Ctx, k: Kind) -> Result<Vec<(Vec<u8>, i64)>> {
    let t = k.request_type;
    let p = ctx.table_prefix();
    let rows = ctx
        .query_rows(&format!(
            "SELECT post_status, COUNT( * ) AS num_posts FROM {p}posts WHERE post_type = 'user_request' AND post_name = '{t}' GROUP BY post_status"
        ))
        .map_err(|e| e.to_string())?;
    Ok(rows
        .iter()
        .map(|r| (field(r, "post_status"), int(&field(r, "num_posts"))))
        .collect())
}

fn views(ctx: &mut Ctx, k: Kind, filter: &str) -> Result<String> {
    let counts = counts(ctx, k)?;
    let total: i64 = counts.iter().map(|(_, n)| *n).sum();
    let base = login::admin_url(ctx, k.page, "admin")?;
    let all = esc_url(ctx, &base)?;
    let mut links = vec![(
        "all".to_string(),
        all.into_bytes(),
        format!(
            "All <span class=\"count\">({})</span>",
            list_table::number(total)
        ),
        filter.is_empty(),
    )];
    for (status, label) in STATUSES {
        let n = counts
            .iter()
            .find(|(s, _)| s == status.as_bytes())
            .map_or(0, |(_, n)| *n);
        if n == 0 {
            continue;
        }
        let url = super::terms::add_args(
            ctx,
            &[("filter-status", Value::String(status.as_bytes().to_vec()))],
            &base,
        )?;
        let url = esc_url(ctx, &url)?;
        links.push((
            (*status).to_string(),
            url.into_bytes(),
            format!(
                "{label} <span class=\"count\">({})</span>",
                list_table::number(n)
            ),
            *status == filter,
        ));
    }
    list_table::views(
        ctx,
        &format!("Filter {} personal data list", k.noun),
        &links,
    )
}

/// column_email() of the export table, with its row actions.
fn column_email(ctx: &mut Ctx, row: &Row, nonce: &str, k: Kind) -> Result<String> {
    let id = int(&field(row, "ID"));
    let email = field(row, "post_title");
    let status = field(row, "post_status");
    let download = format!(
        "<span class=\"export-personal-data\" data-exporters-count=\"3\" data-request-id=\"{id}\" data-nonce=\"{}\"><span class=\"export-personal-data-idle\"><button type=\"button\" class=\"button-link export-personal-data-handle\">Download personal data</button></span><span class=\"export-personal-data-processing hidden\">Downloading data... <span class=\"export-progress\"></span></span><span class=\"export-personal-data-success hidden\"><button type=\"button\" class=\"button-link export-personal-data-handle\">Download personal data again</button></span><span class=\"export-personal-data-failed hidden\">Download failed. <button type=\"button\" class=\"button-link export-personal-data-handle\">Retry</button></span></span>",
        esc_attr(ctx, nonce.as_bytes())?
    );
    let mut actions = Vec::new();
    if k.export {
        actions.push(("download-data", download));
    } else if status != b"request-confirmed" {
        // Force removal before the confirmation (1: the core comment eraser).
        actions.push(("remove-data", format!(
            "<span class=\"remove-personal-data force-remove-personal-data\" data-erasers-count=\"1\" data-request-id=\"{id}\" data-nonce=\"{}\"><span class=\"remove-personal-data-idle\"><button type=\"button\" class=\"button-link remove-personal-data-handle\">Force erase personal data</button></span><span class=\"remove-personal-data-processing hidden\">Erasing data... <span class=\"erasure-progress\"></span></span><span class=\"remove-personal-data-success hidden\">Erasure completed.</span><span class=\"remove-personal-data-failed hidden\">Force erasure has failed. <button type=\"button\" class=\"button-link remove-personal-data-handle\">Retry</button></span></span>",
            esc_attr(ctx, nonce.as_bytes())?
        )));
    }
    if status != b"request-completed" {
        let base = login::admin_url(ctx, k.page, "admin")?;
        let bulk = page::nonce(ctx, "bulk-privacy_requests")?;
        let url = [
            base.as_slice(),
            format!("?action=complete&request_id%5B0%5D={id}&_wpnonce={bulk}").as_bytes(),
        ]
        .concat();
        let url = esc_html(ctx, &url)?;
        let url = esc_url(ctx, url.as_bytes())?;
        let label = esc_attr(
            ctx,
            &[
                b"Mark export request for &#8220;".as_slice(),
                &email,
                b"&#8221; as completed.",
            ]
            .concat(),
        )?;
        actions.push((
            "complete-request",
            format!("<span><a href=\"{url}\" class=\"complete-request\" aria-label=\"{label}\">Complete request</a></span>"),
        ));
    }
    let mailto = esc_url(ctx, &[b"mailto:".as_slice(), &email].concat())?;
    let shown = esc_html(ctx, &email)?;
    Ok(format!(
        "<a href=\"{mailto}\">{shown}</a> {}",
        list_table::row_actions(&actions, false)
    ))
}

fn column_status(ctx: &mut Ctx, row: &Row) -> Result<String> {
    let status = field(row, "post_status");
    let Some((_, label)) = STATUSES
        .iter()
        .find(|(s, _)| s.as_bytes() == status.as_slice())
    else {
        return Ok("-".into());
    };
    let id = int(&field(row, "ID"));
    let meta = |ctx: &mut Ctx, key: &str| -> Result<i64> {
        let p = ctx.table_prefix();
        Ok(ctx
            .query_column(&format!(
                "SELECT meta_value FROM {p}postmeta WHERE post_id = {id} AND meta_key = '{key}' LIMIT 1"
            ))
            .map_err(|e| e.to_string())?
            .first()
            .map_or(0, |v| int(v)))
    };
    let timestamp = match status.as_slice() {
        b"request-confirmed" => meta(ctx, "_wp_user_request_confirmed_timestamp")?,
        b"request-completed" => meta(ctx, "_wp_user_request_completed_timestamp")?,
        _ => 0,
    };
    let mut out = format!(
        "<span class=\"status-label status-{}\">{label}",
        esc_attr(ctx, &status)?
    );
    if timestamp != 0 {
        out.push_str(&format!(
            "<span class=\"status-date\">{}</span>",
            timestamp_as_date(ctx, timestamp)?
        ));
    }
    out.push_str("</span>");
    Ok(out)
}

fn column_next_steps(ctx: &mut Ctx, row: &Row, nonce: &str, k: Kind) -> Result<String> {
    let id = int(&field(row, "ID"));
    Ok(match field(row, "post_status").as_slice() {
        b"request-pending" => "Waiting for confirmation".into(),
        b"request-confirmed" if !k.export => format!(
            "<div class=\"remove-personal-data\" data-force-erase=\"1\" data-erasers-count=\"1\" data-request-id=\"{id}\" data-nonce=\"{}\">\t\t\t\t<span class=\"remove-personal-data-idle\"><button type=\"button\" class=\"button-link remove-personal-data-handle\">Erase personal data</button></span>\n\t\t\t\t<span class=\"remove-personal-data-processing hidden\">Erasing data... <span class=\"erasure-progress\"></span></span>\n\t\t\t\t<span class=\"remove-personal-data-success success-message hidden\" >Erasure completed.</span>\n\t\t\t\t<span class=\"remove-personal-data-failed hidden\">Data erasure has failed. <button type=\"button\" class=\"button-link remove-personal-data-handle\">Retry</button></span>\n\t\t\t\t</div>",
            esc_attr(ctx, nonce.as_bytes())?
        ),
        b"request-confirmed" => format!(
            "<div class=\"export-personal-data\" data-send-as-email=\"1\" data-exporters-count=\"3\" data-request-id=\"{id}\" data-nonce=\"{}\">\t\t\t\t<span class=\"export-personal-data-idle\"><button type=\"button\" class=\"button-link export-personal-data-handle\">Send export link</button></span>\n\t\t\t\t<span class=\"export-personal-data-processing hidden\">Sending email... <span class=\"export-progress\"></span></span>\n\t\t\t\t<span class=\"export-personal-data-success success-message hidden\">Email sent.</span>\n\t\t\t\t<span class=\"export-personal-data-failed hidden\">Email could not be sent. <button type=\"button\" class=\"button-link export-personal-data-handle\">Retry</button></span>\n\t\t\t\t</div>",
            esc_attr(ctx, nonce.as_bytes())?
        ),
        b"request-completed" => {
            let base = login::admin_url(ctx, k.page, "admin")?;
            let bulk = page::nonce(ctx, "bulk-privacy_requests")?;
            let url = [
                base.as_slice(),
                format!("?action=delete&request_id%5B0%5D={id}&_wpnonce={bulk}").as_bytes(),
            ]
            .concat();
            let url = esc_html(ctx, &url)?;
            let url = esc_url(ctx, url.as_bytes())?;
            format!("<a href=\"{url}\">Remove request</a>")
        }
        b"request-failed" => format!(
            "<button type=\"submit\" class=\"button-link\" name=\"privacy_action_email_retry[{id}]\" id=\"privacy_action_email_retry[{id}]\">Retry</button>"
        ),
        _ => String::new(),
    })
}

fn row_html(ctx: &mut Ctx, row: &Row, hidden: &[String], k: Kind) -> Result<String> {
    let id = int(&field(row, "ID"));
    let status = field(row, "post_status");
    let email = field(row, "post_title");
    let nonce = page::nonce(ctx, &format!("wp-privacy-{}-personal-data-{id}", k.noun))?;
    let mut out = format!(
        "<tr id=\"request-{id}\" class=\"status-{}\">",
        esc_attr(ctx, &status)?
    );
    let select = esc_html(ctx, &email)?;
    out.push_str(&format!("<td class=\"check-column\"><input type=\"checkbox\" name=\"request_id[]\" id=\"requester_{id}\" value=\"{id}\" /><label for=\"requester_{id}\"><span class=\"screen-reader-text\">Select {select}</span></label><span class=\"spinner\"></span></td>"));
    for column in columns().iter().skip(1) {
        let mut classes = format!("{0} column-{0}", column.key);
        if column.key == PRIMARY {
            classes.push_str(" has-row-actions column-primary");
        }
        if hidden.iter().any(|h| h == column.key) {
            classes.push_str(" hidden");
        }
        let content = match column.key {
            "email" => column_email(ctx, row, &nonce, k)?,
            "status" => column_status(ctx, row)?,
            "created_timestamp" => {
                let created = wprs_query::wp_query::post_field(row, "post_date_gmt")
                    .unwrap_or_default()
                    .to_vec();
                let created = gmt_timestamp(&created)?;
                timestamp_as_date(ctx, created)?
            }
            _ => column_next_steps(ctx, row, &nonce, k)?,
        };
        if column.key == PRIMARY {
            // The primary cell is a row header labelled by the email, then
            // handle_row_actions()'s toggle.
            let label = esc_attr(ctx, &email)?;
            out.push_str(&format!(
                "<th class='{classes}' data-colname=\"{}\" scope=\"row\" aria-label=\"{label}\">{content}<button type=\"button\" class=\"toggle-row\"><span class=\"screen-reader-text\">Show more details</span></button></th>",
                column.label
            ));
        } else {
            out.push_str(&format!(
                "<td class='{classes}' data-colname=\"{}\">{content}</td>",
                column.label
            ));
        }
    }
    out.push_str("</tr>");
    Ok(out)
}

/// strtotime() of a UTC MySQL datetime.
fn gmt_timestamp(value: &[u8]) -> Result<i64> {
    let text = std::str::from_utf8(value).map_err(|_| "non-UTF-8 date")?;
    chrono::NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S")
        .map(|d| d.and_utc().timestamp())
        .map_err(|_| "unparseable request date".to_string())
}

/// The screens this module serves.
pub(crate) const SCREENS: &[Screen] = &[
    Screen::get_post("export-personal-data.php", |ctx, _, query| {
        serve(ctx, query, EXPORT)
    }),
    Screen::get_post("erase-personal-data.php", |ctx, _, query| {
        serve(ctx, query, ERASE)
    }),
];

/// export-personal-data.php / erase-personal-data.php.
pub(crate) fn serve(ctx: &mut Ctx, query: &str, k: Kind) -> Result<Response> {
    let request =
        Request::parse_with_lists(ctx, query, &["request_id", "privacy_action_email_retry"])?;
    for array in [&request.get, &request.post] {
        for (key, _) in array.iter() {
            let name = match key {
                Key::String(k) => lossy(k),
                Key::Int(n) => n.to_string(),
            };
            if !KNOWN.contains(&name.as_str()) {
                return unsupported(&format!("{} with the {name} argument", k.page));
            }
        }
    }
    let mut admin = match super::screens::bootstrap(ctx, k.page, "")? {
        Ok(admin) => admin,
        Err(denied) => return Ok(denied),
    };
    let allowed = if k.export {
        admin.can(ctx, "export_others_personal_data")?
    } else {
        admin.can(ctx, "erase_others_personal_data")? && admin.can(ctx, "delete_users")?
    };
    if !allowed {
        let message = format!(
            "Sorry, you are not allowed to {} personal data on this site.",
            k.noun
        );
        return super::screens::die(ctx, &admin, &message, None, 500);
    }
    for hook in [
        "wp_privacy_personal_data_exporters",
        "wp_privacy_personal_data_erasers",
        "list_table_primary_column",
        "user_request_key_expiration",
    ] {
        require_unhooked(ctx, hook)?;
    }
    for hook in [
        "manage_{}_columns",
        "manage_{}_sortable_columns",
        "manage_{}_custom_column",
        "views_{}",
        "bulk_actions-{}",
    ] {
        require_unhooked(ctx, &hook.replace("{}", k.screen))?;
    }
    admin.title = if k.export {
        "Export Personal Data"
    } else {
        "Erase Personal Data"
    }
    .into();
    admin.parent_file = "tools.php".into();
    let guide = login::admin_url(ctx, "options-privacy.php?tab=policyguide", "admin")?;
    help(&mut admin, &lossy(&guide), k);
    let notices = handle_actions(ctx, &admin, &request)?;
    // _wp_personal_data_cleanup_requests(): pending requests past the key
    // expiry turn failed.
    wprs_rest::wp_personal_data_cleanup_requests(ctx).map_err(|e| e.to_string())?;
    admin.enqueue_script("privacy-tools")?;
    let per_page_option = format!("{}_requests_per_page", k.request_type);
    let per_page = list_table::items_per_page(ctx, &per_page_option)?;
    let hidden = list_table::hidden_columns(ctx, k.screen, PRIMARY)?;
    // WP_Screen::render_list_table_columns_preferences() skips only the
    // special columns, not the primary one.
    admin.screen.options = Some(list_table::screen_options(
        &columns(),
        &hidden,
        "",
        &per_page_option,
        per_page,
    ));
    let mut notices = notices;
    process_bulk_action(ctx, &admin, &request, &mut notices)?;
    // $_REQUEST['filter-status'] (sanitize_text_field): the list's status;
    // only the request statuses are ported.
    let filter = match request.request_value("filter-status") {
        None => String::new(),
        Some(Value::String(f)) => lossy(&unslash(&f)).trim().to_string(),
        Some(_) => return unsupported("array filter-status arguments"),
    };
    if !filter.is_empty() && !STATUSES.iter().any(|(s, _)| *s == filter) {
        return unsupported("privacy request filters other than the request statuses");
    }
    let (rows, total) = requests(ctx, per_page, k, &filter)?;
    let menu_html = super::menu::output(ctx, &mut admin)?;
    let mut body = page::header(ctx, &mut admin, &menu_html)?;
    let content = render(ctx, &notices, &rows, total, per_page, &hidden, k, &filter)?;
    body.extend(content.into_bytes());
    body.extend(page::footer(ctx, &mut admin)?);
    let headers = page::response_headers(ctx, &admin)?;
    Ok(Response {
        status: 200,
        headers,
        body,
    })
}

#[allow(clippy::too_many_arguments)]
fn render(
    ctx: &mut Ctx,
    notices: &[Notice],
    rows: &[Row],
    total: i64,
    per_page: i64,
    hidden: &[String],
    k: Kind,
    filter: &str,
) -> Result<String> {
    let action = login::admin_url(ctx, k.page, "admin")?;
    let action = esc_url(ctx, &action)?;
    let request_nonce = super::profile::nonce_field(ctx, "personal-data-request", "_wpnonce")?;
    let (title, intro, heading, table_indent, td_tail, confirm) = if k.export {
        (
            "Export Personal Data",
            "This tool helps site owners comply with local laws and regulations by exporting known data for a given user in a .zip file.",
            "Add Data Export Request",
            "\t\t",
            "",
            "export",
        )
    } else {
        (
            "Erase Personal Data",
            "This tool helps site owners comply with local laws and regulations by deleting or anonymizing known data for a given user.",
            "Add Data Erasure Request",
            "\t\t\t",
            "\t",
            "erasure",
        )
    };
    let request_type = k.request_type;
    let mut out = format!(
        "\n<div class=\"wrap nosubsub\">\n\t<h1>{title}</h1>\n\t<p>{intro}</p>\n\t<hr class=\"wp-header-end\" />\n\n\t"
    );
    out.push_str(&settings_errors(ctx, notices)?);
    out.push_str(&format!("\n\t<form action=\"{action}\" method=\"post\" class=\"wp-privacy-request-form\">\n\t\t<h2>{heading}</h2>\n\t\t<div class=\"wp-privacy-request-form-field\">\n{table_indent}<table class=\"form-table\">\n\t\t\t\t<tr>\n\t\t\t\t\t<th scope=\"row\">\n\t\t\t\t\t\t<label for=\"username_or_email_for_privacy_request\">Username or email address</label>\n\t\t\t\t\t</th>\n\t\t\t\t\t<td>\n\t\t\t\t\t\t<input type=\"text\" required class=\"regular-text ltr\" id=\"username_or_email_for_privacy_request\" name=\"username_or_email_for_privacy_request\" />\n\t\t\t\t\t</td>\n\t\t\t\t</tr>\n\t\t\t\t<tr>\n\t\t\t\t\t<th scope=\"row\">\n\t\t\t\t\t\tConfirmation email\t\t\t\t\t</th>\n\t\t\t\t\t<td>{td_tail}\n\t\t\t\t\t\t<input type=\"checkbox\" name=\"send_confirmation_email\" id=\"send_confirmation_email\" value=\"1\" checked=\"checked\" />\n\t\t\t\t\t\t<label for=\"send_confirmation_email\">\n\t\t\t\t\t\t\tSend personal data {confirm} confirmation email.\t\t\t\t\t\t</label>\n\t\t\t\t\t</td>\n\t\t\t\t</tr>\n\t\t\t</table>\n\t\t\t<p class=\"submit\">\n\t\t\t\t<input type=\"submit\" name=\"submit\" id=\"submit\" class=\"button\" value=\"Send Request\"  />\t\t\t</p>\n\t\t</div>\n\t\t{request_nonce}\t\t<input type=\"hidden\" name=\"action\" value=\"add_{request_type}_request\" />\n\t\t<input type=\"hidden\" name=\"type_of_action\" value=\"{request_type}\" />\n\t</form>\n\t<hr />\n\n\t"));
    out.push_str(&views(ctx, k, filter)?);
    out.push_str("\n\t<form class=\"search-form wp-clearfix\">\n\t\t");
    if !rows.is_empty() {
        out.push_str("<p class=\"search-box\">\n\t<label class=\"screen-reader-text\" for=\"requests-search-input\">Search Requests:</label>\n\t<input type=\"search\" id=\"requests-search-input\" name=\"s\" value=\"\" />\n\t\t<input type=\"submit\" id=\"search-submit\" class=\"button button-compact\" value=\"Search Requests\"  /></p>\n\t\t");
    }
    out.push_str(&format!(
        "\t\t<input type=\"hidden\" name=\"filter-status\" value=\"{}\" />\n",
        esc_attr(ctx, filter.as_bytes())?
    ));
    out.push_str("\t\t<input type=\"hidden\" name=\"orderby\" value=\"\" />\n\t\t<input type=\"hidden\" name=\"order\" value=\"\" />\n\t</form>\n\n\t<form method=\"post\">\n\t\t");
    out.push_str(&display(ctx, rows, total, per_page, hidden, k)?);
    out.push_str("\t</form>\n</div>\n\n");
    Ok(out)
}

fn display(
    ctx: &mut Ctx,
    rows: &[Row],
    total: i64,
    per_page: i64,
    hidden: &[String],
    k: Kind,
) -> Result<String> {
    let columns = columns();
    let sort = list_table::current_sort(None, None);
    let pages = if per_page > 0 {
        (total + per_page - 1) / per_page
    } else {
        0
    };
    let mut out = tablenav(ctx, rows, total, pages, "top", k)?;
    let noun = if k.export { "Export" } else { "Erase" };
    out.push_str(&format!(
        "<h2 class='screen-reader-text'>{noun} personal data list</h2>"
    ));
    out.push_str("<table class=\"wp-list-table widefat fixed striped table-view-list privacy_requests\">\n\t\t");
    out.push_str(&list_table::table_description(&columns, &sort));
    out.push_str("\t<thead>\n\t<tr>\n\t\t");
    out.push_str(&list_table::column_headers(
        ctx, &columns, hidden, PRIMARY, &sort, 1,
    )?);
    out.push_str("\t</tr>\n\t</thead>\n\n\t<tbody id=\"the-list\"\n\t\t data-wp-lists='list:privacy_request'\t\t>\n\t\t\t");
    if rows.is_empty() {
        out.push_str(&format!(
            "<tr class=\"no-items\"><td class=\"colspanchange\" colspan=\"{}\">No items found.</td></tr>",
            list_table::column_count(&columns, hidden)
        ));
    } else {
        for row in rows {
            out.push_str(&row_html(ctx, row, hidden, k)?);
        }
    }
    out.push_str("\t\t</tbody>\n\n\t<tfoot>\n\t<tr>\n\t\t");
    out.push_str(&list_table::column_headers(
        ctx, &columns, hidden, PRIMARY, &sort, 2,
    )?);
    out.push_str("\t</tr>\n\t</tfoot>\n\n</table>\n\t\t\t");
    // display_tablenav( 'bottom' ) returns early without items.
    if !rows.is_empty() {
        out.push_str(&tablenav(ctx, rows, total, pages, "bottom", k)?);
    }
    Ok(out)
}

fn tablenav(
    ctx: &mut Ctx,
    rows: &[Row],
    total: i64,
    pages: i64,
    which: &str,
    k: Kind,
) -> Result<String> {
    let mut out = String::new();
    if which == "top" {
        out.push_str(&super::profile::nonce_field(
            ctx,
            "bulk-privacy_requests",
            "_wpnonce",
        )?);
    }
    out.push_str(&format!("\t<div class=\"tablenav {which}\">\n\n"));
    let visibility = if rows.is_empty() { " hidden" } else { "" };
    out.push_str(&format!(
        "\t\t\t\t<div class=\"alignleft actions bulkactions{visibility}\">\n\t\t\t"
    ));
    out.push_str(&list_table::bulk_actions(
        ctx,
        &[
            ("resend", "Resend confirmation requests"),
            ("complete", "Mark requests as completed"),
            ("delete", "Delete requests"),
        ],
        which,
    )?);
    out.push_str("\t\t</div>\n\t\t\t");
    out.push_str(&list_table::pagination(
        ctx,
        total,
        pages,
        1,
        which,
        &format!(
            "{} personal data list navigation",
            if k.export { "Export" } else { "Erase" }
        ),
    )?);
    out.push_str("\n\t\t<br class=\"clear\" />\n\t</div>\n\t\t");
    Ok(out)
}

/// What the erasure Ajax action sends.
pub(crate) enum AjaxReply {
    /// wp_send_json( $value ).
    Json(serde_json::Value),
    /// check_ajax_referer() failing: wp_die( -1, 403 ).
    Forbidden,
}

fn json_error(message: &str) -> Result<AjaxReply> {
    Ok(AjaxReply::Json(serde_json::json!({
        "success": false,
        "data": message,
    })))
}

/// ajax-actions.php::wp_ajax_wp_privacy_erase_personal_data() with the
/// core erasers (wp_comments_personal_data_eraser) and the
/// wp_privacy_personal_data_erasure_page filter's default
/// (wp_privacy_process_personal_data_erasure_page), which completes the
/// request after the last eraser and fires wp_privacy_personal_data_erased
/// (the erasure fulfillment email). Comments to anonymize refuse.
pub(crate) fn ajax_erase(
    ctx: &mut Ctx,
    post: &wprs_php::PhpArray,
    get: &wprs_php::PhpArray,
) -> Result<AjaxReply> {
    for hook in [
        "wp_privacy_personal_data_erasers",
        "wp_privacy_personal_data_erasure_page",
        "wp_privacy_personal_data_erased",
        "check_ajax_referer",
        "user_erasure_fulfillment_email_to",
        "user_erasure_complete_email_subject",
        "user_erasure_fulfillment_email_subject",
        "user_confirmed_action_email_content",
        "user_erasure_fulfillment_email_content",
        "user_erasure_fulfillment_email_headers",
        "user_erasure_complete_email_headers",
        "privacy_policy_url",
    ] {
        require_unhooked(ctx, hook)?;
    }
    let posted = |name: &str| {
        post.get(&Key::from_bytes(name.as_bytes().to_vec()))
            .cloned()
    };
    if !posted("id").is_some_and(|v| v.to_bool()) {
        return json_error("Missing request ID.");
    }
    let id = posted("id").map_or(0, |v| v.to_int());
    if id < 1 {
        return json_error("Invalid request ID.");
    }
    let can = |ctx: &mut Ctx, cap: &str| {
        wprs_auth::capabilities::current_user_can(ctx, cap.as_bytes(), &[])
            .map_err(|e| e.to_string())
    };
    if !can(ctx, "erase_others_personal_data")? || !can(ctx, "delete_users")? {
        return json_error("Sorry, you are not allowed to perform this action.");
    }
    // check_ajax_referer( "wp-privacy-erase-personal-data-$id", 'security' ):
    // $_REQUEST['security'], else _ajax_nonce, else _wpnonce.
    let request_field = |name: &str| {
        post.get(&Key::from_bytes(name.as_bytes().to_vec()))
            .or_else(|| get.get(&Key::from_bytes(name.as_bytes().to_vec())))
            .cloned()
    };
    let nonce = ["security", "_ajax_nonce", "_wpnonce"]
        .iter()
        .find_map(|name| request_field(name));
    let nonce = match nonce {
        Some(Value::String(n)) => n,
        Some(_) => return unsupported("array Ajax nonces"),
        None => Vec::new(),
    };
    if !super::media_ajax::verify_nonce(
        ctx,
        &nonce,
        &format!("wp-privacy-erase-personal-data-{id}"),
    )? {
        return Ok(AjaxReply::Forbidden);
    }
    let rest = |e: wprs_rest::RestError| e.to_string();
    let request = wprs_rest::get_user_request(ctx, id).map_err(rest)?;
    let Some(request) = request.filter(|r| r.action_name == b"remove_personal_data") else {
        return json_error("Invalid request type.");
    };
    if !wprs_formatting::email::is_email(ctx, &request.email).to_bool() {
        return json_error("Invalid email address in request.");
    }
    let Some(eraser) = posted("eraser") else {
        return json_error("Missing eraser index.");
    };
    let eraser = eraser.to_int();
    let Some(page_index) = posted("page") else {
        return json_error("Missing page index.");
    };
    let page_index = page_index.to_int();
    // One eraser: core's comment eraser.
    if eraser < 1 {
        return json_error("Eraser index cannot be less than one.");
    }
    if eraser > 1 {
        return json_error("Eraser index is out of range.");
    }
    if page_index < 1 {
        return json_error("Page index cannot be less than one.");
    }
    // wp_comments_personal_data_eraser( $email, $page ): get_comments() of
    // the author email (status 'all': approved and pending), 500 a page by
    // comment_ID, each anonymized with a direct $wpdb->update().
    for hook in [
        "wp_anonymize_comment",
        "wp_privacy_anonymize_data",
        "clean_comment_cache",
    ] {
        require_unhooked(ctx, hook)?;
    }
    let p = ctx.table_prefix();
    let offset = (page_index - 1) * 500;
    let comments = ctx
        .query_rows(&format!(
            "SELECT * FROM {p}comments WHERE comment_author_email = '{}' AND ( comment_approved = '0' OR comment_approved = '1' ) ORDER BY comment_ID ASC LIMIT {offset}, 500",
            lossy(&wprs_db::esc_sql(&request.email))
        ))
        .map_err(|e| e.to_string())?;
    let (mut removed, mut retained) = (false, false);
    for comment in &comments {
        let id = int(&field(comment, "comment_ID"));
        let ip = anonymize_ip(&field(comment, "comment_author_IP"))?;
        let anonymized: [(&str, Vec<u8>); 6] = [
            ("comment_agent", Vec::new()),
            ("comment_author", b"Anonymous".to_vec()),
            ("comment_author_email", Vec::new()),
            ("comment_author_IP", ip),
            ("comment_author_url", Vec::new()),
            ("user_id", b"0".to_vec()),
        ];
        // mysqli reports the rows whose values changed.
        let changed = anonymized
            .iter()
            .any(|(column, value)| field(comment, column) != *value);
        if !changed {
            retained = true;
            continue;
        }
        let sets: Vec<String> = anonymized
            .iter()
            .map(|(column, value)| format!("`{column}` = '{}'", lossy(&wprs_db::esc_sql(value))))
            .collect();
        ctx.query_rows(&format!(
            "UPDATE `{p}comments` SET {} WHERE `comment_ID` = {id}",
            sets.join(", ")
        ))
        .map_err(|e| e.to_string())?;
        removed = true;
    }
    let done = comments.len() < 500;
    // wp_privacy_process_personal_data_erasure_page(): the last eraser done.
    if done {
        wprs_rest::wp_privacy_completed_request(ctx, id).map_err(rest)?;
        erasure_fulfillment_notification(ctx, id)?;
    }
    Ok(AjaxReply::Json(serde_json::json!({
        "success": true,
        "data": {
            "items_removed": removed,
            "items_retained": retained,
            "messages": [],
            "done": done,
        },
    })))
}

/// user.php::_wp_privacy_send_erasure_fulfillment_notification().
fn erasure_fulfillment_notification(ctx: &mut Ctx, id: i64) -> Result<()> {
    use wprs_mail::notify::{Quotes, wp_specialchars_decode};
    let rest = |e: wprs_rest::RestError| e.to_string();
    let Some(request) = wprs_rest::get_user_request(ctx, id).map_err(rest)? else {
        return Ok(());
    };
    if request.status != b"request-completed"
        || wprs_rest::user_request_user_notified(ctx, id).map_err(rest)?
    {
        return Ok(());
    }
    // switch_to_user_locale( $request->user_id ) or the site locale.
    if request.user_id != 0 {
        let p = ctx.table_prefix();
        let locale = ctx
            .query_column(&format!(
                "SELECT meta_value FROM {p}usermeta WHERE user_id = {} AND meta_key = 'locale' LIMIT 1",
                request.user_id
            ))
            .map_err(|e| e.to_string())?
            .into_iter()
            .next()
            .unwrap_or_default();
        if !locale.is_empty() && locale != b"en_US" {
            return unsupported("erasure fulfillment emails in a user locale");
        }
    }
    // get_privacy_policy_url(): a published policy page's permalink.
    let page_id = page::option(ctx, "wp_page_for_privacy_policy")?.to_int();
    let mut policy_url = Vec::new();
    if page_id != 0 {
        let p = ctx.table_prefix();
        let rows = ctx
            .query_rows(&format!(
                "SELECT * FROM {p}posts WHERE ID = {page_id} LIMIT 1"
            ))
            .map_err(|e| e.to_string())?;
        if let Some(row) = rows.first()
            && field(row, "post_status") == b"publish"
        {
            policy_url = wprs_feeds::content::get_permalink(ctx, row).map_err(|e| e.to_string())?;
        }
    }
    let sitename = wp_specialchars_decode(&page::option_bytes(ctx, "blogname")?, Quotes::Both);
    let siteurl = login::home_url(ctx, "")?;
    let subject = [b"[".as_slice(), &sitename, b"] Erasure Request Fulfilled"].concat();
    let mut content = if policy_url.is_empty() {
        b"Howdy,\n\nYour request to erase your personal data on ###SITENAME### has been completed.\n\nIf you have any follow-up questions or concerns, please contact the site administrator.\n\nRegards,\nAll at ###SITENAME###\n###SITEURL###".to_vec()
    } else {
        b"Howdy,\n\nYour request to erase your personal data on ###SITENAME### has been completed.\n\nIf you have any follow-up questions or concerns, please contact the site administrator.\n\nFor more information, you can also read our privacy policy: ###PRIVACY_POLICY_URL###\n\nRegards,\nAll at ###SITENAME###\n###SITEURL###".to_vec()
    };
    for (needle, with) in [
        (b"###SITENAME###".as_slice(), sitename.as_slice()),
        (b"###PRIVACY_POLICY_URL###", &policy_url),
        (b"###SITEURL###", &siteurl),
    ] {
        content = str_replace(&content, needle, with);
    }
    let sent = wprs_mail::wp_mail(
        ctx,
        Value::String(request.email.clone()),
        Value::String(subject),
        Value::String(content),
        Value::String(Vec::new()),
        Value::Array(wprs_php::PhpArray::new()),
    )
    .map_err(|e| e.to_string())?;
    if sent.to_bool() {
        wprs_rest::mark_user_request_user_notified(ctx, id).map_err(rest)?;
    }
    Ok(())
}

/// functions.php::wp_privacy_anonymize_ip( $ip ): IPv4 keeps three octets,
/// IPv6 its /64 network (inet_ntop of the masked address).
fn anonymize_ip(ip: &[u8]) -> Result<Vec<u8>> {
    if ip.is_empty() || ip == b"0" {
        return Ok(b"0.0.0.0".to_vec());
    }
    let colons = ip.iter().filter(|b| **b == b':').count();
    let dots = ip.iter().filter(|b| **b == b'.').count();
    let (is_v6, is_v4) = (colons > 1, dots == 3);
    if is_v6 && is_v4 {
        return unsupported("anonymizing IPv6 compatibility-mode addresses");
    }
    if is_v6 {
        let text = std::str::from_utf8(ip).map_err(|_| "non-UTF-8 IP")?;
        if text.contains(['[', ']', '%']) {
            return unsupported("anonymizing bracketed or scoped IPv6 addresses");
        }
        if text.bytes().any(|b| !(b.is_ascii_hexdigit() || b == b':')) {
            return Ok(b"::".to_vec());
        }
        let Ok(address) = text.parse::<std::net::Ipv6Addr>() else {
            return Ok(b"::".to_vec());
        };
        let masked = u128::from(address) & 0xffff_ffff_ffff_ffff_0000_0000_0000_0000;
        return Ok(std::net::Ipv6Addr::from(masked).to_string().into_bytes());
    }
    if is_v4 {
        let last = ip.iter().rposition(|b| *b == b'.').unwrap_or(0);
        return Ok([&ip[..last], b".0".as_slice()].concat());
    }
    Ok(b"0.0.0.0".to_vec())
}
