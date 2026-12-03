//! The comment notification emails that `comment_post` sends by default
//! (default-filters.php: wp_new_comment_notify_moderator, then
//! wp_new_comment_notify_postauthor): pluggable.php::wp_notify_moderator and
//! wp_notify_postauthor for ordinary comments posted through
//! wp-comments-post.php. Trackbacks, pingbacks and notes never arrive here.
use crate::{Ctx, login};
use wprs_auth::capabilities::user_can;
use wprs_hooks::apply_filters;
use wprs_mail::notify::{Quotes, wp_specialchars_decode};
use wprs_php::{Key, PhpArray, Value};
use wprs_query::{QueryContext, Row};

type Result<T> = std::result::Result<T, String>;

fn value_to_bytes(value: Value) -> Vec<u8> {
    match value {
        Value::String(bytes) => bytes,
        Value::Int(n) => n.to_string().into_bytes(),
        Value::Float(n) => n.to_string().into_bytes(),
        Value::Bool(true) => b"1".to_vec(),
        Value::Bool(false) | Value::Null => Vec::new(),
        _ => Vec::new(),
    }
}

fn filter_bytes(ctx: &mut Ctx, hook: &str, value: Vec<u8>, args: &[Value]) -> Vec<u8> {
    value_to_bytes(apply_filters(ctx, hook, Value::String(value), args))
}

fn filter_emails(ctx: &mut Ctx, hook: &str, emails: Vec<Vec<u8>>, args: &[Value]) -> Vec<Vec<u8>> {
    let mut arr = PhpArray::new();
    for (i, email) in emails.into_iter().enumerate() {
        arr.insert(Key::Int(i as i64), Value::String(email));
    }
    match apply_filters(ctx, hook, Value::Array(arr), args) {
        Value::Array(filtered) => filtered
            .iter()
            .map(|(_, v)| value_to_bytes(v.clone()))
            .collect(),
        _ => Vec::new(),
    }
}

fn unsupported<T>(what: &str) -> Result<T> {
    Err(format!("not implemented: {what}"))
}

fn field(row: &Row, name: &str) -> Vec<u8> {
    row.iter()
        .find(|(column, _)| column == name)
        .and_then(|(_, value)| value.clone())
        .unwrap_or_default()
}

fn int(bytes: &[u8]) -> i64 {
    Value::String(bytes.to_vec()).to_int()
}

fn option(ctx: &mut Ctx, name: &str) -> Result<Vec<u8>> {
    match wprs_options::get(ctx, name, None).map_err(|e| e.to_string())? {
        Value::String(v) => Ok(v),
        Value::Int(n) => Ok(n.to_string().into_bytes()),
        Value::Bool(true) => Ok(b"1".to_vec()),
        Value::Bool(false) | Value::Null => Ok(Vec::new()),
        _ => unsupported(&format!("non-scalar {name} option")),
    }
}

fn row(ctx: &mut Ctx, sql: &str) -> Result<Option<Row>> {
    Ok(ctx
        .query_rows(sql)
        .map_err(|e| e.to_string())?
        .into_iter()
        .next())
}

fn can(ctx: &mut Ctx, user: i64, cap: &[u8], args: &[Value]) -> Result<bool> {
    user_can(ctx, user, cap, args).map_err(|e| e.to_string())
}

/// switch_to_user_locale() for a recipient (looked up by email) or
/// switch_to_locale( get_locale() ): only the site locale (en_US) is ported.
fn require_site_locale(ctx: &mut Ctx, email: &[u8]) -> Result<()> {
    let prefix = ctx.table_prefix();
    let escaped =
        String::from_utf8(wprs_db::esc_sql(email)).map_err(|_| "non-UTF-8 email".to_string())?;
    let locale = row(
        ctx,
        &format!(
            "SELECT m.meta_value FROM {prefix}users u JOIN {prefix}usermeta m ON m.user_id = u.ID AND m.meta_key = 'locale' WHERE u.user_email = '{escaped}' ORDER BY u.ID, m.umeta_id LIMIT 1"
        ),
    )?
    .map(|r| field(&r, "meta_value"))
    .unwrap_or_default();
    if !locale.is_empty() && locale != b"en_US" {
        return unsupported("notification emails in a recipient's locale");
    }
    Ok(())
}

/// The recipients each notification would mail, decided before the comment
/// is written so an unported branch refuses without a partial write.
pub(crate) fn check(ctx: &mut Ctx, post_id: i64, approved: &[u8]) -> Result<()> {
    let enabled = |value: Vec<u8>| !value.is_empty() && value != b"0";
    let notify_moderator = approved == b"0" && enabled(option(ctx, "moderation_notify")?);
    let notify_author = approved == b"1" && enabled(option(ctx, "comments_notify")?);
    if !notify_moderator && !notify_author {
        return Ok(());
    }
    let admin_email = option(ctx, "admin_email")?;
    require_site_locale(ctx, &admin_email)?;
    let prefix = ctx.table_prefix();
    if let Some(post) = row(
        ctx,
        &format!("SELECT post_author FROM {prefix}posts WHERE ID = {post_id} LIMIT 1"),
    )? {
        let author = int(&field(&post, "post_author"));
        if let Some(user) = row(
            ctx,
            &format!("SELECT user_email FROM {prefix}users WHERE ID = {author} LIMIT 1"),
        )? {
            let email = field(&user, "user_email");
            if !email.is_empty() {
                require_site_locale(ctx, &email)?;
            }
        }
    }
    Ok(())
}

/// wp_new_comment_notify_postauthor()'s default decision for `comment` with
/// comment_approved `approved`: notes follow wp_notes_notify (default 1)
/// whatever their status; other comments notify once approved while
/// comments_notify is on, then filtered by `notify_post_author`.
fn maybe_notify_postauthor(ctx: &mut Ctx, comment: &Row, approved: &[u8]) -> Result<bool> {
    let enabled = |value: Vec<u8>| !value.is_empty() && value != b"0";
    let comment_id = int(&field(comment, "comment_ID"));
    let maybe_notify = if field(comment, "comment_type") == b"note" {
        wprs_options::get(ctx, "wp_notes_notify", Some(Value::Int(1)))
            .map_err(|e| e.to_string())?
            .to_bool()
    } else {
        approved == b"1" && enabled(option(ctx, "comments_notify")?)
    };
    Ok(apply_filters(
        ctx,
        "notify_post_author",
        Value::Bool(maybe_notify),
        &[Value::Int(comment_id)],
    )
    .to_bool())
}

/// Before wp_set_comment_status() writes `status` while the
/// wp_new_comment_notify_postauthor action is added: refuse what the
/// notification would need and is not ported.
pub(crate) fn status_check(ctx: &mut Ctx, comment_id: i64, status: &[u8]) -> Result<()> {
    let prefix = ctx.table_prefix();
    let Some(comment) = row(
        ctx,
        &format!("SELECT * FROM {prefix}comments WHERE comment_ID = {comment_id} LIMIT 1"),
    )?
    else {
        return Ok(());
    };
    if !maybe_notify_postauthor(ctx, &comment, status)? {
        return Ok(());
    }
    let kind = field(&comment, "comment_type");
    if kind == b"note"
        && wprs_hooks::HookContext::hooks(ctx)
            .has("get_edit_post_link", None, None)
            .to_bool()
    {
        return unsupported("callbacks on get_edit_post_link");
    }
    let post_id = int(&field(&comment, "comment_post_ID"));
    if let Some(user) = row(
        ctx,
        &format!(
            "SELECT u.user_email FROM {prefix}posts p JOIN {prefix}users u ON u.ID = p.post_author WHERE p.ID = {post_id} LIMIT 1"
        ),
    )? {
        let email = field(&user, "user_email");
        if !email.is_empty() {
            require_site_locale(ctx, &email)?;
        }
    }
    Ok(())
}

/// comment.php::wp_get_note_mentioned_user_ids( $content ).
pub(crate) fn note_mentioned_user_ids(content: &[u8]) -> Vec<i64> {
    if !content
        .windows(b"wp-note-mention".len())
        .any(|w| w == b"wp-note-mention")
    {
        return Vec::new();
    }
    let mut ids = Vec::new();
    let mut processor = wprs_html::tag_processor::TagProcessor::new(content.to_vec());
    let query = wprs_html::tag_processor::Query {
        tag_name: Some(b"SPAN".to_vec()),
        class_name: Some(b"wp-note-mention".to_vec()),
        ..Default::default()
    };
    while processor.next_tag(Some(&query)) {
        for class_name in processor.class_list() {
            if let Some(digits) = class_name.strip_prefix(b"user-")
                && !digits.is_empty()
                && digits.iter().all(|b| b.is_ascii_digit())
            {
                if let Ok(s) = std::str::from_utf8(digits)
                    && let Ok(user_id) = s.parse::<i64>()
                    && user_id > 0
                    && !ids.contains(&user_id)
                {
                    ids.push(user_id);
                }
                break;
            }
        }
    }
    ids
}

/// Before a REST note by `user_id` on `post_id` is inserted or updated: the
/// rest_insert_comment callbacks wp_new_comment_via_rest_notify_postauthor
/// (create and update) and wp_notify_note_mentions (create only) may email the
/// post author and mentioned users. Check hooks and recipient locales before
/// the write.
pub(crate) fn note_check(
    ctx: &mut Ctx,
    user_id: i64,
    post_id: i64,
    content: &[u8],
    creating: bool,
) -> Result<()> {
    if wprs_hooks::HookContext::hooks(ctx)
        .has("get_edit_post_link", None, None)
        .to_bool()
    {
        return unsupported("callbacks on get_edit_post_link");
    }
    let notify = wprs_options::get(ctx, "wp_notes_notify", Some(Value::Int(1)))
        .map_err(|e| e.to_string())?
        .to_bool();
    if !notify {
        return Ok(());
    }
    let prefix = ctx.table_prefix();
    let post_author = if post_id != 0 {
        row(
            ctx,
            &format!("SELECT post_author FROM {prefix}posts WHERE ID = {post_id} LIMIT 1"),
        )?
        .map(|p| int(&field(&p, "post_author")))
        .unwrap_or(0)
    } else {
        0
    };
    if creating {
        for mentioned_id in note_mentioned_user_ids(content) {
            if mentioned_id == user_id || mentioned_id == post_author {
                continue;
            }
            if let Some(user) = row(
                ctx,
                &format!("SELECT user_email FROM {prefix}users WHERE ID = {mentioned_id} LIMIT 1"),
            )? {
                let email = field(&user, "user_email");
                if !email.is_empty() && email != b"0" {
                    require_site_locale(ctx, &email)?;
                }
            }
        }
    }
    if post_id == 0 || post_author == 0 {
        return Ok(());
    }
    let Some(user) = row(
        ctx,
        &format!("SELECT user_email FROM {prefix}users WHERE ID = {post_author} LIMIT 1"),
    )?
    else {
        return Ok(());
    };
    let email = field(&user, "user_email");
    if email.is_empty()
        || email == b"0"
        || user_id == post_author
        || ctx.current_user as i64 == post_author
        || !can(ctx, post_author, b"read_post", &[Value::Int(post_id)])?
    {
        return Ok(());
    }
    require_site_locale(ctx, &email)
}

/// comment.php::wp_new_comment_via_rest_notify_postauthor( $comment ) and
/// comment.php::wp_notify_note_mentions( $comment, $request, $creating ),
/// hooked to `rest_insert_comment` in default-filters.php order.
pub(crate) fn rest_insert_comment(ctx: &mut Ctx, comment_id: i64, creating: bool) -> Result<()> {
    let prefix = ctx.table_prefix();
    let Some(comment) = row(
        ctx,
        &format!("SELECT * FROM {prefix}comments WHERE comment_ID = {comment_id} LIMIT 1"),
    )?
    else {
        return Ok(());
    };
    if field(&comment, "comment_type") == b"note" {
        let approved = field(&comment, "comment_approved");
        if maybe_notify_postauthor(ctx, &comment, &approved)? {
            notify_postauthor(ctx, &comment)?;
        }
        if creating {
            notify_note_mentions(ctx, &comment)?;
        }
    }
    Ok(())
}

/// comment.php::wp_notify_note_mentions( $comment, $request, true ).
fn notify_note_mentions(ctx: &mut Ctx, comment: &Row) -> Result<()> {
    let notify = wprs_options::get(ctx, "wp_notes_notify", Some(Value::Int(1)))
        .map_err(|e| e.to_string())?
        .to_bool();
    if !notify {
        return Ok(());
    }
    let mentioned = note_mentioned_user_ids(&field(comment, "comment_content"));
    if mentioned.is_empty() {
        return Ok(());
    }
    let prefix = ctx.table_prefix();
    let comment_id = int(&field(comment, "comment_ID"));
    let author_id = int(&field(comment, "user_id"));
    let post_id = int(&field(comment, "comment_post_ID"));
    let post = if post_id != 0 {
        row(
            ctx,
            &format!("SELECT * FROM {prefix}posts WHERE ID = {post_id} LIMIT 1"),
        )?
    } else {
        None
    };
    let post_author_id = post
        .as_ref()
        .map(|p| int(&field(p, "post_author")))
        .unwrap_or(0);
    for user_id in mentioned {
        if user_id == author_id || user_id == post_author_id {
            continue;
        }
        let Some(user) = row(
            ctx,
            &format!("SELECT user_email FROM {prefix}users WHERE ID = {user_id} LIMIT 1"),
        )?
        else {
            continue;
        };
        let email = field(&user, "user_email");
        if email.is_empty() || email == b"0" {
            continue;
        }
        if !can(ctx, user_id, b"edit_comment", &[Value::Int(comment_id)])? {
            continue;
        }
        send_note_notification(ctx, user_id, &email, comment, post.as_ref())?;
    }
    Ok(())
}

/// comment.php::wp_send_note_notification( $user, $comment, $post ).
fn send_note_notification(
    ctx: &mut Ctx,
    user_id: i64,
    user_email: &[u8],
    comment: &Row,
    post: Option<&Row>,
) -> Result<()> {
    let blogname = wp_specialchars_decode(
        &login::bloginfo_display(ctx, "name", "blogname")?,
        Quotes::Both,
    );
    let post_title = match post {
        Some(p) => {
            let raw = wprs_feeds::content::get_the_title(ctx, p).map_err(|e| e.to_string())?;
            wp_specialchars_decode(&raw, Quotes::Both)
        }
        None => Vec::new(),
    };
    let comment_author = field(comment, "comment_author");
    let author_name: &[u8] = if comment_author.is_empty() || comment_author == b"0" {
        b"Someone"
    } else {
        &comment_author
    };
    let stripped = wprs_formatting::text::strip_all_tags::<String>(
        &Value::String(field(comment, "comment_content")),
        false,
    )
    .map_err(|e| e.to_string())?;
    let content = wp_specialchars_decode(&stripped, Quotes::None);
    let edit_link = match post {
        Some(p) => {
            let post_id = int(&field(p, "ID"));
            edit_post_link_for(ctx, user_id, post_id, p)?
        }
        None => Vec::new(),
    };
    let message = [
        author_name,
        b" mentioned you in a note on \"",
        &post_title,
        b"\".",
    ]
    .concat();
    let subject = [
        b"[".as_slice(),
        &blogname,
        b"] You were mentioned in a note on \"",
        &post_title,
        b"\"",
    ]
    .concat();
    let mut lines: Vec<Vec<u8>> = vec![message, Vec::new()];
    if !content.is_empty() {
        lines.push(content);
    }
    if !edit_link.is_empty() {
        lines.push(Vec::new());
        lines.push([b"Edit This: ".as_slice(), &edit_link].concat());
    }
    let body = lines.join(&b'\n');
    let charset = option(ctx, "blog_charset")?;
    let headers = [
        b"Content-Type: text/plain; charset=\"".as_slice(),
        &charset,
        b"\"",
    ]
    .concat();
    wprs_mail::wp_mail(
        ctx,
        Value::String(user_email.to_vec()),
        Value::String(subject),
        Value::String(body),
        Value::String(headers),
        Value::Array(PhpArray::new()),
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// comment.php::wp_new_comment_notify_postauthor( $comment_id ), the
/// wp_set_comment_status action callback added by an approval.
pub(crate) fn new_comment_notify_postauthor(ctx: &mut Ctx, comment_id: i64) -> Result<()> {
    let prefix = ctx.table_prefix();
    let Some(comment) = row(
        ctx,
        &format!("SELECT * FROM {prefix}comments WHERE comment_ID = {comment_id} LIMIT 1"),
    )?
    else {
        return Ok(());
    };
    let approved = field(&comment, "comment_approved");
    if maybe_notify_postauthor(ctx, &comment, &approved)? {
        notify_postauthor(ctx, &comment)?;
    }
    Ok(())
}

/// WP_Http::is_ip_address, then gethostbyaddr(): the host name, or the
/// address itself when it has none.
fn comment_author_domain(ip: &[u8]) -> Vec<u8> {
    let Ok(text) = std::str::from_utf8(ip) else {
        return Vec::new();
    };
    let Ok(address) = text.parse::<std::net::IpAddr>() else {
        return Vec::new();
    };
    match dns_lookup::lookup_addr(&address) {
        Ok(host) => host.into_bytes(),
        Err(_) => ip.to_vec(),
    }
}

/// number_format_i18n() for en_US: thousands separated by commas.
fn number_format(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}

fn admin_url(ctx: &mut Ctx, path: &str) -> Result<Vec<u8>> {
    login::admin_url(ctx, path, "admin")
}

fn line(message: &mut Vec<u8>, parts: &[&[u8]]) {
    for part in parts {
        message.extend_from_slice(part);
    }
    message.extend_from_slice(b"\r\n");
}

fn mail(
    ctx: &mut Ctx,
    to: &[u8],
    subject: &[u8],
    message: Vec<u8>,
    headers: Vec<u8>,
) -> Result<()> {
    wprs_mail::wp_mail(
        ctx,
        Value::String(to.to_vec()),
        Value::String(wp_specialchars_decode(subject, Quotes::None)),
        Value::String(message),
        Value::String(headers),
        Value::Array(PhpArray::new()),
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// comment.php::wp_new_comment_notify_moderator and
/// wp_new_comment_notify_postauthor, in their default-filters.php order.
pub(crate) fn comment_post(ctx: &mut Ctx, comment_id: i64) -> Result<()> {
    let prefix = ctx.table_prefix();
    let Some(comment) = row(
        ctx,
        &format!("SELECT * FROM {prefix}comments WHERE comment_ID = {comment_id} LIMIT 1"),
    )?
    else {
        return Ok(());
    };
    let approved = field(&comment, "comment_approved");
    let maybe_moderate = {
        let notify = option(ctx, "moderation_notify")?;
        approved == b"0" && !notify.is_empty() && notify != b"0"
    };
    if apply_filters(
        ctx,
        "notify_moderator",
        Value::Bool(maybe_moderate),
        &[Value::Int(comment_id)],
    )
    .to_bool()
    {
        notify_moderator(ctx, &comment)?;
    }
    if maybe_notify_postauthor(ctx, &comment, &approved)? {
        notify_postauthor(ctx, &comment)?;
    }
    Ok(())
}

/// pluggable.php::wp_notify_moderator for a comment.
fn notify_moderator(ctx: &mut Ctx, comment: &Row) -> Result<()> {
    let prefix = ctx.table_prefix();
    let comment_id = int(&field(comment, "comment_ID"));
    let post_id = int(&field(comment, "comment_post_ID"));
    let Some(post) = row(
        ctx,
        &format!("SELECT * FROM {prefix}posts WHERE ID = {post_id} LIMIT 1"),
    )?
    else {
        return unsupported("moderation emails for a missing post");
    };
    let author = int(&field(&post, "post_author"));
    let admin_email = option(ctx, "admin_email")?;
    let mut emails = vec![admin_email.clone()];
    if let Some(user) = row(
        ctx,
        &format!("SELECT user_email FROM {prefix}users WHERE ID = {author} LIMIT 1"),
    )? {
        let email = field(&user, "user_email");
        if can(ctx, author, b"edit_comment", &[Value::Int(comment_id)])?
            && !email.is_empty()
            && email != b"0"
            && !email.eq_ignore_ascii_case(&admin_email)
        {
            emails.push(email);
        }
    }
    let domain = comment_author_domain(&field(comment, "comment_author_IP"));
    let waiting = ctx
        .query_column(&format!(
            "SELECT COUNT(*) FROM {prefix}comments WHERE comment_approved = '0'"
        ))
        .map_err(|e| e.to_string())?
        .first()
        .map_or(0, |v| int(v));
    let blogname = wp_specialchars_decode(&option(ctx, "blogname")?, Quotes::Both);
    let content = wp_specialchars_decode(&field(comment, "comment_content"), Quotes::None);
    let title = field(&post, "post_title");
    let permalink = wprs_feeds::content::get_permalink(ctx, &post).map_err(|e| e.to_string())?;
    let parent = int(&field(comment, "comment_parent"));
    let comment_type = field(comment, "comment_type");
    let emails = filter_emails(
        ctx,
        "comment_moderation_recipients",
        emails,
        &[Value::Int(comment_id)],
    );
    let message_headers = filter_bytes(
        ctx,
        "comment_moderation_headers",
        Vec::new(),
        &[Value::Int(comment_id)],
    );
    for email in emails {
        require_site_locale(ctx, &email)?;
        let mut message = Vec::new();
        match comment_type.as_slice() {
            b"trackback" => {
                line(
                    &mut message,
                    &[
                        b"A new trackback on the post \"",
                        &title,
                        b"\" is waiting for your approval",
                    ],
                );
                line(&mut message, &[&permalink, b"\r\n"]);
                line(
                    &mut message,
                    &[
                        b"Website: ",
                        &field(comment, "comment_author"),
                        b" (IP address: ",
                        &field(comment, "comment_author_IP"),
                        b", ",
                        &domain,
                        b")",
                    ],
                );
                line(
                    &mut message,
                    &[b"URL: ", &field(comment, "comment_author_url")],
                );
                line(
                    &mut message,
                    &[b"Trackback excerpt: \r\n", &content, b"\r\n"],
                );
            }
            b"pingback" => {
                line(
                    &mut message,
                    &[
                        b"A new pingback on the post \"",
                        &title,
                        b"\" is waiting for your approval",
                    ],
                );
                line(&mut message, &[&permalink, b"\r\n"]);
                line(
                    &mut message,
                    &[
                        b"Website: ",
                        &field(comment, "comment_author"),
                        b" (IP address: ",
                        &field(comment, "comment_author_IP"),
                        b", ",
                        &domain,
                        b")",
                    ],
                );
                line(
                    &mut message,
                    &[b"URL: ", &field(comment, "comment_author_url")],
                );
                line(
                    &mut message,
                    &[b"Pingback excerpt: \r\n", &content, b"\r\n"],
                );
            }
            _ => {
                line(
                    &mut message,
                    &[
                        b"A new comment on the post \"",
                        &title,
                        b"\" is waiting for your approval",
                    ],
                );
                line(&mut message, &[&permalink, b"\r\n"]);
                line(
                    &mut message,
                    &[
                        b"Author: ",
                        &field(comment, "comment_author"),
                        b" (IP address: ",
                        &field(comment, "comment_author_IP"),
                        b", ",
                        &domain,
                        b")",
                    ],
                );
                line(
                    &mut message,
                    &[b"Email: ", &field(comment, "comment_author_email")],
                );
                line(
                    &mut message,
                    &[b"URL: ", &field(comment, "comment_author_url")],
                );
                if parent != 0 {
                    let url = admin_url(
                        ctx,
                        &format!("comment.php?action=editcomment&c={parent}#wpbody-content"),
                    )?;
                    line(&mut message, &[b"In reply to: ", &url]);
                }
                line(&mut message, &[b"Comment: \r\n", &content, b"\r\n"]);
            }
        }
        let approve = admin_url(
            ctx,
            &format!("comment.php?action=approve&c={comment_id}#wpbody-content"),
        )?;
        line(&mut message, &[b"Approve it: ", &approve]);
        // EMPTY_TRASH_DAYS keeps its default (30); configuring it is refused.
        let trash = admin_url(
            ctx,
            &format!("comment.php?action=trash&c={comment_id}#wpbody-content"),
        )?;
        line(&mut message, &[b"Trash it: ", &trash]);
        let spam = admin_url(
            ctx,
            &format!("comment.php?action=spam&c={comment_id}#wpbody-content"),
        )?;
        line(&mut message, &[b"Spam it: ", &spam]);
        let count = number_format(waiting);
        let waiting_line = if waiting == 1 {
            format!(
                "Currently {count} comment is waiting for approval. Please visit the moderation panel:"
            )
        } else {
            format!(
                "Currently {count} comments are waiting for approval. Please visit the moderation panel:"
            )
        };
        line(&mut message, &[waiting_line.as_bytes()]);
        let panel = admin_url(
            ctx,
            "edit-comments.php?comment_status=moderated#wpbody-content",
        )?;
        line(&mut message, &[&panel]);
        let subject = [
            b"[".as_slice(),
            &blogname,
            b"] Please moderate: \"",
            &title,
            b"\"",
        ]
        .concat();
        let message = filter_bytes(
            ctx,
            "comment_moderation_text",
            message,
            &[Value::Int(comment_id)],
        );
        let subject = filter_bytes(
            ctx,
            "comment_moderation_subject",
            subject,
            &[Value::Int(comment_id)],
        );
        mail(ctx, &email, &subject, message, message_headers.clone())?;
    }
    Ok(())
}

/// PHP urlencode() for template slugs in get_edit_post_link().
fn php_urlencode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// link-template.php::get_edit_post_link( $post_id, 'url' ).
fn edit_post_link(ctx: &mut Ctx, post_id: i64, post: &Row) -> Result<Vec<u8>> {
    let user_id = ctx.current_user as i64;
    edit_post_link_for(ctx, user_id, post_id, post)
}

fn edit_post_link_for(ctx: &mut Ctx, user_id: i64, post_id: i64, post: &Row) -> Result<Vec<u8>> {
    if !can(ctx, user_id, b"edit_post", &[Value::Int(post_id)])? {
        return Ok(Vec::new());
    }
    let post_type = field(post, "post_type");
    match post_type.as_slice() {
        b"post" | b"page" | b"attachment" | b"wp_block" => {
            admin_url(ctx, &format!("post.php?post={post_id}&action=edit"))
        }
        b"revision" => admin_url(ctx, &format!("revision.php?revision={post_id}")),
        b"wp_navigation" => admin_url(
            ctx,
            &format!("site-editor.php?p=%2Fwp_navigation%2F{post_id}&canvas=edit"),
        ),
        b"wp_template" | b"wp_template_part" => {
            let ty = String::from_utf8_lossy(&post_type);
            let mut raw = option(ctx, "stylesheet")?;
            raw.extend_from_slice(b"//");
            raw.extend_from_slice(&field(post, "post_name"));
            let slug = php_urlencode(&raw);
            admin_url(
                ctx,
                &format!("site-editor.php?p=%2F{ty}%2F{slug}&canvas=edit"),
            )
        }
        b"wp_global_styles" => admin_url(ctx, "/site-editor.php?canvas=edit"),
        b"nav_menu_item"
        | b"custom_css"
        | b"customize_changeset"
        | b"oembed_cache"
        | b"user_request"
        | b"wp_font_family"
        | b"wp_font_face" => Ok(Vec::new()),
        _ => unsupported("get_edit_post_link for non-core post types"),
    }
}

/// pluggable.php::wp_notify_postauthor for a comment or note.
fn notify_postauthor(ctx: &mut Ctx, comment: &Row) -> Result<()> {
    let prefix = ctx.table_prefix();
    let comment_id = int(&field(comment, "comment_ID"));
    let post_id = int(&field(comment, "comment_post_ID"));
    if post_id == 0 {
        return Ok(());
    }
    let Some(post) = row(
        ctx,
        &format!("SELECT * FROM {prefix}posts WHERE ID = {post_id} LIMIT 1"),
    )?
    else {
        return Ok(());
    };
    let author = int(&field(&post, "post_author"));
    let author_user_email = row(
        ctx,
        &format!("SELECT user_email FROM {prefix}users WHERE ID = {author} LIMIT 1"),
    )?
    .map(|user| field(&user, "user_email"));
    let initial_emails = match &author_user_email {
        Some(email) => vec![email.clone()],
        None => Vec::new(),
    };
    let comment_id_str = Value::String(comment_id.to_string().into_bytes());
    let mut emails: Vec<Vec<u8>> = filter_emails(
        ctx,
        "comment_notification_recipients",
        initial_emails,
        std::slice::from_ref(&comment_id_str),
    )
    .into_iter()
    .filter(|e| !e.is_empty() && e != b"0")
    .collect();
    if emails.is_empty() {
        return Ok(());
    }
    // array_flip() deduplicates preserving the last occurrence; match order by
    // keeping unique addresses.
    let mut unique_emails = Vec::new();
    for addr in emails {
        if !unique_emails.contains(&addr) {
            unique_emails.push(addr);
        }
    }
    emails = unique_emails;
    let notify_author = apply_filters(
        ctx,
        "comment_notification_notify_author",
        Value::Bool(false),
        std::slice::from_ref(&comment_id_str),
    )
    .to_bool();
    if let Some(ref author_email_addr) = author_user_email
        && !notify_author
        && (int(&field(comment, "user_id")) == author
            || ctx.current_user as i64 == author
            || !can(ctx, author, b"read_post", &[Value::Int(post_id)])?)
    {
        emails.retain(|addr| addr != author_email_addr);
    }
    if emails.is_empty() {
        return Ok(());
    }
    let domain = comment_author_domain(&field(comment, "comment_author_IP"));
    let blogname = wp_specialchars_decode(&option(ctx, "blogname")?, Quotes::Both);
    let content = wp_specialchars_decode(&field(comment, "comment_content"), Quotes::None);
    let home = login::home_url(ctx, "")?;
    let host = match wprs_formatting::url_parse::wp_parse_url(&home, 1) {
        Value::String(host) => host,
        _ => Vec::new(),
    };
    let wp_email = [
        b"wordpress@".as_slice(),
        host.strip_prefix(b"www.").unwrap_or(&host),
    ]
    .concat();
    let comment_author = field(comment, "comment_author");
    let author_email = field(comment, "comment_author_email");
    let (from, reply_to) = if comment_author.is_empty() {
        (
            [b"From: \"".as_slice(), &blogname, b"\" <", &wp_email, b">"].concat(),
            (!author_email.is_empty()).then(|| [b"Reply-To: ".as_slice(), &author_email].concat()),
        )
    } else {
        (
            [
                b"From: \"".as_slice(),
                &comment_author,
                b"\" <",
                &wp_email,
                b">",
            ]
            .concat(),
            (!author_email.is_empty()).then(|| {
                [
                    b"Reply-To: \"".as_slice(),
                    &author_email,
                    b"\" <",
                    &author_email,
                    b">",
                ]
                .concat()
            }),
        )
    };
    let charset = option(ctx, "blog_charset")?;
    let mut headers = [
        from.as_slice(),
        b"\nContent-Type: text/plain; charset=\"",
        &charset,
        b"\"\n",
    ]
    .concat();
    if let Some(reply_to) = reply_to {
        headers.extend_from_slice(&reply_to);
        headers.push(b'\n');
    }
    let headers = filter_bytes(
        ctx,
        "comment_notification_headers",
        headers,
        std::slice::from_ref(&comment_id_str),
    );
    let title = field(&post, "post_title");
    let comment_type = field(comment, "comment_type");
    for email in emails {
        require_site_locale(ctx, &email)?;
        let mut message = Vec::new();
        let subject = match comment_type.as_slice() {
            b"trackback" => {
                line(
                    &mut message,
                    &[b"New trackback on your post \"", &title, b"\""],
                );
                line(
                    &mut message,
                    &[
                        b"Website: ",
                        &comment_author,
                        b" (IP address: ",
                        &field(comment, "comment_author_IP"),
                        b", ",
                        &domain,
                        b")",
                    ],
                );
                line(
                    &mut message,
                    &[b"URL: ", &field(comment, "comment_author_url")],
                );
                line(&mut message, &[b"Comment: \r\n", &content, b"\r\n"]);
                line(
                    &mut message,
                    &[b"You can see all trackbacks on this post here:"],
                );
                [
                    b"[".as_slice(),
                    &blogname,
                    b"] Trackback: \"",
                    &title,
                    b"\"",
                ]
                .concat()
            }
            b"pingback" => {
                line(
                    &mut message,
                    &[b"New pingback on your post \"", &title, b"\""],
                );
                line(
                    &mut message,
                    &[
                        b"Website: ",
                        &comment_author,
                        b" (IP address: ",
                        &field(comment, "comment_author_IP"),
                        b", ",
                        &domain,
                        b")",
                    ],
                );
                line(
                    &mut message,
                    &[b"URL: ", &field(comment, "comment_author_url")],
                );
                line(&mut message, &[b"Comment: \r\n", &content, b"\r\n"]);
                line(
                    &mut message,
                    &[b"You can see all pingbacks on this post here:"],
                );
                [b"[".as_slice(), &blogname, b"] Pingback: \"", &title, b"\""].concat()
            }
            b"note" => {
                line(&mut message, &[b"New note on your post \"", &title, b"\""]);
                line(
                    &mut message,
                    &[
                        b"Author: ",
                        &comment_author,
                        b" (IP address: ",
                        &field(comment, "comment_author_IP"),
                        b", ",
                        &domain,
                        b")",
                    ],
                );
                line(&mut message, &[b"Email: ", &author_email]);
                let note_body: &[u8] = if content.is_empty() || content == b"0" {
                    b"resolved/reopened"
                } else {
                    &content
                };
                line(&mut message, &[b"Note: \r\n", note_body, b"\r\n"]);
                line(&mut message, &[b"You can see all notes on this post here:"]);
                [b"[".as_slice(), &blogname, b"] Note: \"", &title, b"\""].concat()
            }
            _ => {
                let parent = int(&field(comment, "comment_parent"));
                line(
                    &mut message,
                    &[b"New comment on your post \"", &title, b"\""],
                );
                line(
                    &mut message,
                    &[
                        b"Author: ",
                        &comment_author,
                        b" (IP address: ",
                        &field(comment, "comment_author_IP"),
                        b", ",
                        &domain,
                        b")",
                    ],
                );
                line(&mut message, &[b"Email: ", &author_email]);
                line(
                    &mut message,
                    &[b"URL: ", &field(comment, "comment_author_url")],
                );
                if parent != 0 && can(ctx, author, b"edit_comment", &[Value::Int(parent)])? {
                    let url = admin_url(
                        ctx,
                        &format!("comment.php?action=editcomment&c={parent}#wpbody-content"),
                    )?;
                    line(&mut message, &[b"In reply to: ", &url]);
                }
                line(&mut message, &[b"Comment: \r\n", &content, b"\r\n"]);
                line(
                    &mut message,
                    &[b"You can see all comments on this post here:"],
                );
                [b"[".as_slice(), &blogname, b"] Comment: \"", &title, b"\""].concat()
            }
        };
        if comment_type == b"note" {
            let edit_link = edit_post_link(ctx, post_id, &post)?;
            line(&mut message, &[&edit_link]);
        } else {
            let permalink =
                wprs_feeds::content::get_permalink(ctx, &post).map_err(|e| e.to_string())?;
            line(&mut message, &[&permalink, b"#comments\r\n"]);
            let link =
                wprs_theme::comments::comment_link(ctx, comment).map_err(|e| e.to_string())?;
            line(&mut message, &[b"Permalink: ", &link]);
            if can(ctx, author, b"edit_comment", &[Value::Int(comment_id)])? {
                let trash = admin_url(
                    ctx,
                    &format!("comment.php?action=trash&c={comment_id}#wpbody-content"),
                )?;
                line(&mut message, &[b"Trash it: ", &trash]);
                let spam = admin_url(
                    ctx,
                    &format!("comment.php?action=spam&c={comment_id}#wpbody-content"),
                )?;
                line(&mut message, &[b"Spam it: ", &spam]);
            }
        }
        let message = filter_bytes(
            ctx,
            "comment_notification_text",
            message,
            std::slice::from_ref(&comment_id_str),
        );
        let subject = filter_bytes(
            ctx,
            "comment_notification_subject",
            subject,
            std::slice::from_ref(&comment_id_str),
        );
        mail(ctx, &email, &subject, message, headers.clone())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn number_format_groups_thousands() {
        assert_eq!(super::number_format(1), "1");
        assert_eq!(super::number_format(1234567), "1,234,567");
    }

    #[test]
    fn note_mentioned_user_ids_matches_wp_core() {
        assert_eq!(
            super::note_mentioned_user_ids(b"plain text"),
            Vec::<i64>::new()
        );
        assert_eq!(
            super::note_mentioned_user_ids(
                b"Hi <span class=\"wp-note-mention user-4\">@ed</span> and <span class=\"user-2 wp-note-mention\">@au</span> and <span class=\"wp-note-mention user-4\">@ed</span>"
            ),
            vec![4, 2]
        );
        assert_eq!(
            super::note_mentioned_user_ids(
                b"<div class=\"wp-note-mention user-3\">not span</div><span class=\"wp-note-mention user-0\">zero</span><span class=\"user-5\">no class</span>"
            ),
            Vec::<i64>::new()
        );
    }
}
