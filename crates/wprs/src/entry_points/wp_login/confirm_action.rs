//! wp-login.php?action=confirmaction: a personal data request's emailed
//! confirmation link. wp_validate_user_request_key(), the
//! user_request_action_confirmed action's two core callbacks
//! (_wp_privacy_account_request_confirmed and
//! _wp_privacy_send_request_confirmation_notification, the "Action
//! Confirmed" email to the site administrator) and the confirmation page.
use super::{Ctx, Login, Result, WpError, die_page, option_bytes, unsupported};
use wprs_feeds::Response;
use wprs_php::{Key, Value};

/// user_request_action_confirmed's core callbacks run inline (priorities 10
/// and 12); other callbacks must come after them.
const CONFIRMED_LAST_CORE: i64 = 12;

/// wp_die( $message ): the default handler's 500 page.
fn die(ctx: &mut Ctx, message: &[u8], headers: Vec<(String, String)>) -> Result<Response> {
    let body = [
        b"<div class=\"wp-die-message\">".as_slice(),
        message,
        b"</div>",
    ]
    .concat();
    die_page(ctx, b"WordPress &rsaquo; Error", &body, 500, headers)
}

fn rest(error: wprs_rest::RestError) -> String {
    error.to_string()
}

/// wp_user_request_action_description( $action_name ).
fn action_description(ctx: &mut Ctx, action: &[u8]) -> Vec<u8> {
    let description = match action {
        b"export_personal_data" => b"Export Personal Data".to_vec(),
        b"remove_personal_data" => b"Erase Personal Data".to_vec(),
        other => [b"Confirm the \"".as_slice(), other, b"\" action"].concat(),
    };
    wprs_hooks::apply_filters(
        ctx,
        "user_request_action_description",
        Value::String(description),
        &[Value::String(action.to_vec())],
    )
    .to_string_bytes()
}

/// The WP_User_Request object a filter receives.
fn request_value(request: &wprs_rest::UserRequest) -> Value {
    let mut props = wprs_php::PhpArray::new();
    let mut put = |name: &str, value: Value| {
        props.insert(Key::from_bytes(name.as_bytes().to_vec()), value);
    };
    put("ID", Value::Int(request.id));
    put("user_id", Value::Int(request.user_id));
    put("email", Value::String(request.email.clone()));
    put("action_name", Value::String(request.action_name.clone()));
    put("status", Value::String(request.status.clone()));
    put("modified_timestamp", Value::Int(request.modified_timestamp));
    put("confirm_key", Value::String(request.confirm_key.clone()));
    Value::Object {
        class: "WP_User_Request".into(),
        properties: props,
    }
}

/// user.php::wp_validate_user_request_key(): Err is the WP_Error message.
fn validate_key(
    ctx: &mut Ctx,
    request: Option<&wprs_rest::UserRequest>,
    key: &[u8],
) -> Result<std::result::Result<(), &'static [u8]>> {
    // wp_validate_user_request_key() reads $request->confirm_key before its
    // `! $request` check, so a missing request emits PHP warnings ahead of
    // the error page; that output is not ported.
    let Some(request) = request else {
        return unsupported("confirmaction for a missing request (PHP warnings)");
    };
    if request.confirm_key.is_empty() || request.modified_timestamp == 0 {
        return Ok(Err(b"Invalid personal data request."));
    }
    if !matches!(
        request.status.as_slice(),
        b"request-pending" | b"request-failed"
    ) {
        return Ok(Err(b"This personal data request has expired."));
    }
    if key.is_empty() || key == b"0" {
        return Ok(Err(
            b"The confirmation key is missing from this personal data request.",
        ));
    }
    let expiration_duration =
        wprs_hooks::apply_filters(ctx, "user_request_key_expiration", Value::Int(86_400), &[])
            .to_int();
    let expiration = request.modified_timestamp + expiration_duration;
    if wprs_auth::fast_hash::wp_verify_fast_hash(key, &request.confirm_key) != Some(true) {
        return Ok(Err(
            b"The confirmation key is invalid for this personal data request.",
        ));
    }
    if wprs_auth::cookie::AuthContext::now(ctx) > expiration {
        return Ok(Err(
            b"The confirmation key has expired for this personal data request.",
        ));
    }
    Ok(Ok(()))
}

/// user.php::_wp_privacy_send_request_confirmation_notification( $request_id ).
fn send_confirmation_notification(ctx: &mut Ctx, id: i64) -> Result<()> {
    use wprs_mail::notify::{Quotes, wp_specialchars_decode};
    let Some(request) = wprs_rest::get_user_request(ctx, id).map_err(rest)? else {
        return Ok(());
    };
    if request.status != b"request-confirmed" {
        return Ok(());
    }
    if wprs_rest::user_request_admin_notified(ctx, id).map_err(rest)? {
        return Ok(());
    }
    // $manage_url is unset (an undefined-variable notice, then '') for
    // other action names.
    let manage_url = match request.action_name.as_slice() {
        b"export_personal_data" => super::admin_url(ctx, "export-personal-data.php", "admin")?,
        b"remove_personal_data" => super::admin_url(ctx, "erase-personal-data.php", "admin")?,
        _ => return unsupported("confirmation notices for custom request actions"),
    };
    let description = action_description(ctx, &request.action_name);
    // get_site_option( 'admin_email' ) on a single site.
    let admin_email = option_bytes(ctx, "admin_email")?;
    let admin_email = wprs_hooks::apply_filters(
        ctx,
        "user_request_confirmed_email_to",
        Value::String(admin_email),
        &[request_value(&request)],
    );
    let sitename = wp_specialchars_decode(&option_bytes(ctx, "blogname")?, Quotes::Both);
    let siteurl = super::home_url(ctx, "")?;
    let mut email_data = wprs_php::PhpArray::new();
    for (name, value) in [
        ("request", request_value(&request)),
        ("user_email", Value::String(request.email.clone())),
        ("description", Value::String(description.clone())),
        ("manage_url", Value::String(manage_url.clone())),
        ("sitename", Value::String(sitename.clone())),
        ("siteurl", Value::String(siteurl.clone())),
        ("admin_email", admin_email.clone()),
    ] {
        email_data.insert(Key::from_bytes(name.as_bytes().to_vec()), value);
    }
    let email_data = Value::Array(email_data);
    let subject = [
        b"[".as_slice(),
        &sitename,
        b"] Action Confirmed: ",
        &description,
    ]
    .concat();
    let subject = wprs_hooks::apply_filters(
        ctx,
        "user_request_confirmed_email_subject",
        Value::String(subject),
        &[Value::String(sitename.clone()), email_data.clone()],
    )
    .to_string_bytes();
    let sanitize_url = |ctx: &mut Ctx, url: &[u8]| -> Result<Vec<u8>> {
        match wprs_formatting::url::sanitize_url(ctx, Value::String(url.to_vec()), Value::Null) {
            Ok(Value::String(url)) => Ok(url),
            Ok(_) => unsupported("non-string sanitize_url result"),
            Err(error) => Err(format!("sanitize_url: {error:?}")),
        }
    };
    let manage_url = sanitize_url(ctx, &manage_url)?;
    let siteurl = sanitize_url(ctx, &siteurl)?;
    let content = b"Howdy,\n\nA user data privacy request has been confirmed on ###SITENAME###:\n\nUser: ###USER_EMAIL###\nRequest: ###DESCRIPTION###\n\nYou can view and manage these data privacy requests here:\n\n###MANAGE_URL###\n\nRegards,\nAll at ###SITENAME###\n###SITEURL###".to_vec();
    let content = wprs_hooks::apply_filters_deprecated(
        ctx,
        "user_confirmed_action_email_content",
        &[Value::String(content), email_data.clone()],
        b"5.8.0",
        b"user_request_confirmed_email_content or user_erasure_fulfillment_email_content",
        b"",
        false,
    );
    let content = wprs_hooks::apply_filters(
        ctx,
        "user_request_confirmed_email_content",
        content,
        std::slice::from_ref(&email_data),
    )
    .to_string_bytes();
    let content = str_replace(content, b"###SITENAME###", &sitename);
    let content = str_replace(content, b"###USER_EMAIL###", &request.email);
    let content = str_replace(content, b"###DESCRIPTION###", &description);
    let content = str_replace(content, b"###MANAGE_URL###", &manage_url);
    let content = str_replace(content, b"###SITEURL###", &siteurl);
    let headers = wprs_hooks::apply_filters(
        ctx,
        "user_request_confirmed_email_headers",
        Value::String(Vec::new()),
        &[
            Value::String(subject.clone()),
            Value::String(content.clone()),
            Value::Int(id),
            email_data,
        ],
    );
    let sent = wprs_mail::wp_mail(
        ctx,
        admin_email,
        Value::String(subject),
        Value::String(content),
        headers,
        Value::Array(wprs_php::PhpArray::new()),
    )
    .map_err(|e| e.to_string())?;
    if sent.to_bool() {
        wprs_rest::mark_user_request_admin_notified(ctx, id).map_err(rest)?;
    }
    Ok(())
}

/// str_replace() of one byte string.
fn str_replace(text: Vec<u8>, needle: &[u8], with: &[u8]) -> Vec<u8> {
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

impl Login {
    /// wp-login.php `case 'confirmaction'`: Some is a wp_die response, None
    /// means the page was written to `self.out`.
    pub(super) fn confirm_action(
        &mut self,
        ctx: &mut Ctx,
        headers: Vec<(String, String)>,
    ) -> Result<Option<Response>> {
        if ctx
            .hooks
            .lowest_priority("user_request_action_confirmed")
            .is_some_and(|p| p < CONFIRMED_LAST_CORE)
        {
            return unsupported("user_request_action_confirmed callbacks before the core ones");
        }
        let key = |name: &str| Key::from_bytes(name.as_bytes().to_vec());
        let Some(request_id) = self.query_get.get(&key("request_id")).cloned() else {
            return die(ctx, b"Missing request ID.", headers).map(Some);
        };
        let Some(confirm_key) = self.query_get.get(&key("confirm_key")).cloned() else {
            return die(ctx, b"Missing confirm key.", headers).map(Some);
        };
        let (Value::String(request_id), Value::String(confirm_key)) = (request_id, confirm_key)
        else {
            return unsupported("array confirmaction arguments");
        };
        // (int) $_GET['request_id'], then absint() in the validator.
        let id = Value::String(request_id).to_int().abs();
        // sanitize_text_field( wp_unslash( $_GET['confirm_key'] ) ).
        let confirm_key = wprs_formatting::comment::stripslashes(&confirm_key);
        let confirm_key =
            match wprs_formatting::text::sanitize_text_field(ctx, Value::String(confirm_key)) {
                Ok(Value::String(key)) => key,
                Ok(_) => return unsupported("non-string sanitize_text_field result"),
                Err(error) => return Err(format!("sanitize_text_field: {error:?}")),
            };
        let request = wprs_rest::get_user_request(ctx, id).map_err(rest)?;
        if let Err(message) = validate_key(ctx, request.as_ref(), &confirm_key)? {
            return die(ctx, message, headers).map(Some);
        }
        // do_action( 'user_request_action_confirmed', $request_id ).
        wprs_rest::wp_privacy_account_request_confirmed(ctx, id).map_err(rest)?;
        send_confirmation_notification(ctx, id)?;
        wprs_hooks::do_action(ctx, "user_request_action_confirmed", &[Value::Int(id)]);
        let message = wprs_rest::user_api::wp_privacy_account_request_confirmed_message(ctx, id)
            .map_err(rest)?
            .to_string_bytes();
        self.header(ctx, "User action confirmed.", &message, &WpError::default())?;
        self.footer(ctx, "")?;
        Ok(None)
    }
}
