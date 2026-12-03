//! wp-login.php?action=register with users_can_register on: the
//! registration form, register_new_user() and the register_new_user
//! action's default callback, wp_send_new_user_notifications() /
//! wp_new_user_notification( $user_id, null, 'both' ).
use super::{
    Ctx, Login, Result, WpError, admin_notice, esc_attr, esc_url, filter, get_password_reset_key,
    option_bytes, require_unhooked, site_url, unsupported, wp_login_url, wp_lostpassword_url,
};
use wprs_hooks::{apply_filters, do_action};
use wprs_php::{Key, PhpArray, Value};

fn k(name: &str) -> Key {
    Key::from_bytes(name.as_bytes().to_vec())
}

/// Callbacks on these would change what is written or mailed; they are
/// refused before the first write.
const HOOKS: &[&str] = &[
    "random_password",
    "validate_username",
    "add_user_metadata",
    "update_user_metadata",
    "sanitize_user_meta_default_password_nag",
];

/// The outcome of a registration POST.
pub(crate) enum Registered {
    /// A user was created: wp-login.php redirects.
    User(u64),
    /// The errors to show on the form.
    Errors(WpError),
}

/// sanitize_user( $username, $strict ).
fn sanitize_user(ctx: &mut Ctx, username: &[u8], strict: bool) -> Result<Vec<u8>> {
    wprs_formatting::slug::sanitize_user::<_, std::convert::Infallible>(ctx, username, strict)
        .map_err(|e| e.to_string())
}

/// user.php::register_new_user( $user_login, $user_email ).
pub(crate) fn register_new_user(
    ctx: &mut Ctx,
    user_login: &[u8],
    user_email: &[u8],
) -> Result<Registered> {
    for hook in HOOKS {
        require_unhooked(ctx, hook)?;
    }
    let mut errors = WpError::default();
    let mut sanitized = sanitize_user(ctx, user_login, false)?;
    let user_email = filter(ctx, "user_registration_email", user_email, &[])?;
    // validate_username(): the strict sanitization leaves it unchanged.
    let strict = sanitize_user(ctx, user_login, true)?;
    let valid = strict == user_login && !strict.is_empty();
    if sanitized.is_empty() {
        errors.add(
            "empty_username",
            super::tr(ctx, "<strong>Error:</strong> Please enter a username.")?.into_bytes(),
            false,
        );
    } else if !valid {
        errors.add(
            "invalid_username",
            super::tr(
                ctx,
                "<strong>Error:</strong> This username is invalid because it uses illegal characters. Please enter a valid username.",
            )?
            .into_bytes(),
            false,
        );
        sanitized = Vec::new();
    } else if wprs_model::user::username_exists(ctx, &sanitized)
        .map_err(|e| e.to_string())?
        .is_some()
    {
        errors.add(
            "username_exists",
            super::tr(
                ctx,
                "<strong>Error:</strong> This username is already registered. Please choose another one.",
            )?
            .into_bytes(),
            false,
        );
    } else {
        let illegal = apply_filters(
            ctx,
            "illegal_user_logins",
            Value::Array(PhpArray::new()),
            &[],
        );
        let lower = sanitized.to_ascii_lowercase();
        let listed = match illegal {
            Value::Array(list) => list.iter().any(
                |(_, name)| matches!(name, Value::String(name) if name.to_ascii_lowercase() == lower),
            ),
            Value::Null => false,
            _ => return unsupported("non-array illegal_user_logins"),
        };
        if listed {
            errors.add(
                "invalid_username",
                super::tr(
                    ctx,
                    "<strong>Error:</strong> Sorry, that username is not allowed.",
                )?
                .into_bytes(),
                false,
            );
        }
    }
    if user_email.is_empty() {
        errors.add(
            "empty_email",
            super::tr(
                ctx,
                "<strong>Error:</strong> Please type your email address.",
            )?
            .into_bytes(),
            false,
        );
    } else if !wprs_formatting::email::is_email(ctx, &user_email).to_bool() {
        errors.add(
            "invalid_email",
            super::tr(
                ctx,
                "<strong>Error:</strong> The email address is not correct.",
            )?
            .into_bytes(),
            false,
        );
    } else if wprs_model::user::email_exists(ctx, &user_email)
        .map_err(|e| e.to_string())?
        .is_some()
    {
        let login = wp_login_url(ctx)?;
        let login = esc_url(ctx, &login)?;
        let login_str = super::lossy(&login);
        let tpl = super::tr(
            ctx,
            "<strong>Error:</strong> This email address is already registered. <a href=\"%s\">Log in</a> with this address or choose another one.",
        )?;
        errors.add(
            "email_exists",
            tpl.replacen("%s", &login_str, 1).into_bytes(),
            false,
        );
    }
    let err_val = errors.to_value();
    do_action(
        ctx,
        "register_post",
        &[
            Value::String(sanitized.clone()),
            Value::String(user_email.clone()),
            err_val.clone(),
        ],
    );
    let filtered_err = apply_filters(
        ctx,
        "registration_errors",
        err_val,
        &[
            Value::String(sanitized.clone()),
            Value::String(user_email.clone()),
        ],
    );
    let mut errors = WpError::from_value(filtered_err, errors);
    if errors.has_errors() {
        return Ok(Registered::Errors(errors));
    }
    // A locale cookie that names an installed language would be stored as
    // the user's locale; only the site locale is ported.
    let wp_lang = ctx
        .cookies
        .iter()
        .find(|(name, _)| name == b"wp_lang")
        .map(|(_, value)| value.clone())
        .filter(|value| !value.is_empty() && value != b"0");
    if let Some(wp_lang) = &wp_lang {
        let languages = super::get_available_languages(ctx)?;
        if languages.iter().any(|language| language == wp_lang) {
            return unsupported("registering with a wp_lang locale cookie");
        }
    }
    let password = wprs_auth::pluggable::generate_password(12).map_err(|e| e.to_string())?;
    let user_id = match wprs_model::user::create_user(
        ctx,
        &sanitized,
        password.as_bytes(),
        &user_email,
    ) {
        Ok(id) => id,
        Err(wprs_model::ModelError::Invalid(..)) => {
            let admin = option_bytes(ctx, "admin_email")?;
            let admin = esc_attr(ctx, &admin)?;
            errors.add(
                    "registerfail",
                    [
                        b"<strong>Error:</strong> Could not register you&hellip; please contact the <a href=\"mailto:".as_slice(),
                        &admin,
                        b"\">site admin</a>!",
                    ]
                    .concat(),
                    false,
                );
            return Ok(Registered::Errors(errors));
        }
        Err(error) => return Err(error.to_string()),
    };
    // update_user_meta( $user_id, 'default_password_nag', true ).
    wprs_model::meta::update(
        ctx,
        wprs_model::meta::MetaType::User,
        user_id,
        b"default_password_nag",
        Value::Bool(true),
    )
    .map_err(|e| e.to_string())?;
    // do_action( 'register_new_user', $user_id ):
    // wp_send_new_user_notifications( $user_id, 'both' ) at priority 10, then
    // any user callbacks.
    wp_new_user_notification(ctx, user_id, true)?;
    do_action(ctx, "register_new_user", &[Value::Int(user_id as i64)]);
    Ok(Registered::User(user_id))
}

/// The locale meta of the user with this email (switch_to_user_locale), or
/// of `user_id`; only the site locale (en_US) is ported.
fn require_site_locale(ctx: &mut Ctx, condition: &str) -> Result<()> {
    use wprs_query::QueryContext;
    let prefix = ctx.table_prefix();
    let rows = ctx
        .query_rows(&format!(
            "SELECT m.meta_value FROM {prefix}users u JOIN {prefix}usermeta m ON m.user_id = u.ID AND m.meta_key = 'locale' WHERE {condition} ORDER BY u.ID, m.umeta_id LIMIT 1"
        ))
        .map_err(|e| e.to_string())?;
    let locale = rows
        .first()
        .and_then(|row| wprs_query::wp_query::post_field(row, "meta_value"))
        .unwrap_or_default();
    if !locale.is_empty() && locale != b"en_US" {
        return unsupported("new user notification emails in a user locale");
    }
    Ok(())
}

/// pluggable.php::wp_new_user_notification( $user_id, null, $notify ) for
/// 'both' (`to_user`) or 'admin'.
pub(crate) fn wp_new_user_notification(ctx: &mut Ctx, user_id: u64, to_user: bool) -> Result<()> {
    use wprs_mail::notify::{
        Quotes, email_array, email_field_bytes, email_field_value, rawurlencode, sprintf_one,
        wp_specialchars_decode, wp_user_object,
    };
    use wprs_query::QueryContext;
    let prefix = ctx.table_prefix();
    let row = ctx
        .query_rows(&format!(
            "SELECT user_login, user_email FROM {prefix}users WHERE ID = {user_id} LIMIT 1"
        ))
        .map_err(|e| e.to_string())?
        .into_iter()
        .next()
        .ok_or("new user row")?;
    let column = |name| {
        wprs_query::wp_query::post_field(&row, name)
            .unwrap_or_default()
            .to_vec()
    };
    let (login, email) = (column("user_login"), column("user_email"));
    let user_obj = wp_user_object(user_id, &login, &email);
    let blogname = wp_specialchars_decode(&option_bytes(ctx, "blogname")?, Quotes::Both);
    let send = |to: Value, subject: Vec<u8>, message: Vec<u8>, headers: Value, ctx: &mut Ctx| {
        wprs_mail::wp_mail(
            ctx,
            to,
            Value::String(wp_specialchars_decode(&subject, Quotes::None)),
            Value::String(message),
            headers,
            Value::Array(PhpArray::new()),
        )
        .map(|_| ())
        .map_err(|e| e.to_string())
    };

    // To the site administrator.
    let send_to_admin = apply_filters(
        ctx,
        "wp_send_new_user_notification_to_admin",
        Value::Bool(true),
        std::slice::from_ref(&user_obj),
    ) == Value::Bool(true);
    if send_to_admin {
        let admin_email = option_bytes(ctx, "admin_email")?;
        let escaped = String::from_utf8(wprs_db::esc_sql(&admin_email))
            .map_err(|_| "non-UTF-8 admin_email".to_string())?;
        require_site_locale(ctx, &format!("u.user_email = '{escaped}'"))?;
        let message = [
            b"New user registration on your site ".as_slice(),
            &blogname,
            b":\r\n\r\nUsername: ",
            &login,
            b"\r\n\r\nEmail: ",
            &email,
            b"\r\n",
        ]
        .concat();
        let defaults = email_array(
            admin_email.clone(),
            b"[%s] New User Registration".to_vec(),
            message.clone(),
            Vec::new(),
        );
        let filtered = apply_filters(
            ctx,
            "wp_new_user_notification_email_admin",
            Value::Array(defaults),
            &[user_obj.clone(), Value::String(blogname.clone())],
        );
        let to = email_field_value(&filtered, "to", Value::String(admin_email));
        let subject = sprintf_one(
            &email_field_bytes(&filtered, "subject", b"[%s] New User Registration".to_vec()),
            &blogname,
        );
        let message = email_field_bytes(&filtered, "message", message);
        let headers = email_field_value(&filtered, "headers", Value::String(Vec::new()));
        send(to, subject, message, headers, ctx)?;
    }

    let send_to_user = apply_filters(
        ctx,
        "wp_send_new_user_notification_to_user",
        Value::Bool(true),
        std::slice::from_ref(&user_obj),
    ) == Value::Bool(true);
    if !to_user || !send_to_user {
        return Ok(());
    }

    // To the new user, with a link to set the password.
    let Some(key) = get_password_reset_key(ctx, user_id, &login)? else {
        return Ok(());
    };
    ctx.cache.flush();
    require_site_locale(ctx, &format!("u.ID = {user_id}"))?;
    let path = format!(
        "wp-login.php?login={}&key={}&action=rp",
        rawurlencode(&login),
        String::from_utf8_lossy(&key)
    );
    let url = site_url(ctx, &path, Some("login"))?;
    let message = [
        b"To set your password, visit the following address:\r\n\r\n".as_slice(),
        &url,
        b"\r\n",
    ]
    .concat();
    let defaults = email_array(
        email.clone(),
        b"[%s] Login Details".to_vec(),
        message.clone(),
        Vec::new(),
    );
    let filtered = apply_filters(
        ctx,
        "wp_new_user_notification_email",
        Value::Array(defaults),
        &[user_obj, Value::String(blogname.clone())],
    );
    let to = email_field_value(&filtered, "to", Value::String(email));
    let subject = sprintf_one(
        &email_field_bytes(&filtered, "subject", b"[%s] Login Details".to_vec()),
        &blogname,
    );
    let message = email_field_bytes(&filtered, "message", message);
    let headers = email_field_value(&filtered, "headers", Value::String(Vec::new()));
    send(to, subject, message, headers, ctx)
}

impl Login {
    /// The Registration Form page (wp-login.php `case 'register'`).
    pub(super) fn register(
        &mut self,
        ctx: &mut Ctx,
        user_login: &[u8],
        user_email: &[u8],
        errors: WpError,
    ) -> Result<()> {
        // $_REQUEST['redirect_to']: POST wins over GET.
        let requested = [self.post.get(&k("redirect_to")), self.get("redirect_to")]
            .into_iter()
            .flatten()
            .next()
            .cloned();
        let registration_redirect = match requested {
            Some(Value::String(v)) if !v.is_empty() && v != b"0" => v,
            Some(Value::String(_)) | None => Vec::new(),
            Some(_) => return unsupported("non-string redirect_to"),
        };
        require_unhooked(ctx, "registration_redirect")?;
        let redirect_to = registration_redirect;
        let notice_msg = super::tr(ctx, "Register For This Site")?;
        let notice = admin_notice(
            notice_msg.as_bytes(),
            "info",
            "",
            &["message", "register"],
            true,
        )?;
        let title_reg = super::tr(ctx, "Registration Form")?;
        self.header(ctx, &title_reg, &notice, &errors)?;
        let action = site_url(ctx, "wp-login.php?action=register", Some("login_post"))?;
        let action = esc_url(ctx, &action)?;
        let lbl_user = super::tr(ctx, "Username")?;
        let lbl_email = super::tr(ctx, "Email")?;
        let lbl_passmail = super::tr(ctx, "Registration confirmation will be emailed to you.")?;
        let lbl_register_raw = super::tr(ctx, "Register")?;
        let lbl_register = esc_attr(ctx, lbl_register_raw.as_bytes())?;
        let lbl_login = super::tr(ctx, "Log in")?;
        let lbl_lost = super::tr(ctx, "Lost your password?")?;
        self.w("\t\t<form name=\"registerform\" id=\"registerform\" action=\"");
        self.wb(&action);
        self.w("\" method=\"post\" novalidate=\"novalidate\">\n\t\t\t<p>\n\t\t\t\t<label for=\"user_login\">");
        self.w(&lbl_user);
        self.w("</label>\n\t\t\t\t<input type=\"text\" name=\"user_login\" id=\"user_login\" class=\"input ltr\" value=\"");
        let value = esc_attr(ctx, user_login)?;
        self.wb(&value);
        self.w("\" size=\"20\" autocapitalize=\"off\" autocomplete=\"username\" required=\"required\" />\n\t\t\t</p>\n\t\t\t<p>\n\t\t\t\t<label for=\"user_email\">");
        self.w(&lbl_email);
        self.w("</label>\n\t\t\t\t<input type=\"email\" name=\"user_email\" id=\"user_email\" class=\"input\" value=\"");
        let value = esc_attr(ctx, user_email)?;
        self.wb(&value);
        self.w(
            "\" size=\"25\" autocomplete=\"email\" required=\"required\" />\n\t\t\t</p>\n\t\t\t",
        );
        do_action(ctx, "register_form", &[]);
        self.w("\t\t\t<p id=\"reg_passmail\">\n\t\t\t\t");
        self.w(&lbl_passmail);
        self.w("\t\t\t</p>\n\t\t\t<input type=\"hidden\" name=\"redirect_to\" value=\"");
        let redirect = esc_attr(ctx, &redirect_to)?;
        self.wb(&redirect);
        self.w("\" />\n\t\t\t<p class=\"submit\">\n\t\t\t\t<input type=\"submit\" name=\"wp-submit\" id=\"wp-submit\" class=\"button button-primary button-large\" value=\"");
        self.wb(&lbl_register);
        self.w("\" />\n\t\t\t</p>\n\t\t</form>\n\n\t\t<p id=\"nav\">\n\t\t\t<a class=\"wp-login-log-in\" href=\"");
        let login = wp_login_url(ctx)?;
        let login = esc_url(ctx, &login)?;
        self.wb(&login);
        self.w("\">");
        self.w(&lbl_login);
        self.w("</a>\n\t\t\t");
        let separator = super::esc_html(ctx, &self.separator.clone())?;
        self.wb(&separator);
        let lost = wp_lostpassword_url(ctx)?;
        let lost = esc_url(ctx, &lost)?;
        let link = [
            b"<a class=\"wp-login-lost-password\" href=\"".as_slice(),
            &lost,
            b"\">",
            lbl_lost.as_bytes(),
            b"</a>",
        ]
        .concat();
        let link = filter(ctx, "lost_password_html_link", &link, &[])?;
        self.wb(&link);
        self.w("\t\t</p>\n\t\t");
        self.footer(ctx, "user_login")
    }
}
