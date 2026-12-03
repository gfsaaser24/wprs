//! pluggable.php wp_salt, wp_hash, nonces and auth cookies, plus
//! WP_User_Meta_Session_Tokens::verify.
//!
//! Salts come from the configured key/salt constants. Missing, empty or
//! duplicated constants would make PHP read or generate `*_key`/`*_salt` site
//! options; that branch is not ported and fails explicitly. Callbacks are
//! honored on the string/integer filters (`salt`, `nonce_life`,
//! `nonce_user_logged_out`, `auth_cookie`); auth-cookie actions are fired.
use hmac::{Hmac, Mac};
use md5::Md5;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt;
use wprs_hooks::{HookContext, apply_filters, do_action};
use wprs_php::{Key, PhpArray, Value};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthError {
    Unsupported(&'static str),
    Database,
}
impl fmt::Display for AuthError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported(part) => {
                write!(f, "Authentication behavior is not implemented: {part}")
            }
            Self::Database => f.write_str("Authentication database operation failed"),
        }
    }
}
impl std::error::Error for AuthError {}

/// The wp-config key/salt constants that are defined, by name.
#[derive(Debug, Clone, Default)]
pub struct Secrets {
    constants: BTreeMap<&'static str, Vec<u8>>,
}
const NAMES: [&str; 10] = [
    "AUTH_KEY",
    "AUTH_SALT",
    "SECURE_AUTH_KEY",
    "SECURE_AUTH_SALT",
    "LOGGED_IN_KEY",
    "LOGGED_IN_SALT",
    "NONCE_KEY",
    "NONCE_SALT",
    "SECRET_KEY",
    "SECRET_SALT",
];
impl Secrets {
    /// Build from defined constants; `lookup` returns a defined string value.
    pub fn new(mut lookup: impl FnMut(&str) -> Option<Vec<u8>>) -> Self {
        let mut constants = BTreeMap::new();
        for name in NAMES {
            if let Some(value) = lookup(name) {
                constants.insert(name, value);
            }
        }
        Self { constants }
    }
    pub(crate) fn get(&self, name: &str) -> Option<&[u8]> {
        self.constants.get(name).map(Vec::as_slice)
    }
    /// wp_salt's $duplicated_keys: a value defined twice, or the placeholder.
    fn duplicated(&self, value: &[u8]) -> bool {
        value == b"put your unique phrase here"
            || self
                .constants
                .values()
                .filter(|v| v.as_slice() == value)
                .count()
                > 1
    }
    fn usable(&self, name: &str) -> Option<&[u8]> {
        self.get(name)
            .filter(|v| !v.is_empty() && v != b"0" && !self.duplicated(v))
    }
}

pub trait AuthContext: HookContext {
    fn secrets(&self) -> &Secrets;
    /// time().
    fn now(&self) -> i64;
    /// `get_site_option( $name )` as a string for a stored salt or key; `None`
    /// when absent, empty or unreadable (wp_salt() then generates one, which
    /// this port does not).
    fn stored_secret(&mut self, _name: &str) -> Option<Vec<u8>> {
        None
    }
}

pub fn hmac_md5_hex(data: &[u8], key: &[u8]) -> String {
    let mut mac = Hmac::<Md5>::new_from_slice(key).expect("HMAC accepts any key");
    mac.update(data);
    hex(&mac.finalize().into_bytes())
}
pub fn hmac_sha256_hex(data: &[u8], key: &[u8]) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("HMAC accepts any key");
    mac.update(data);
    hex(&mac.finalize().into_bytes())
}
pub fn sha256_hex(data: &[u8]) -> String {
    hex(&Sha256::digest(data))
}
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
fn text(bytes: &[u8]) -> Value {
    Value::String(bytes.to_vec())
}
fn string(value: Value) -> Result<Vec<u8>, AuthError> {
    match value {
        Value::String(s) => Ok(s),
        Value::Int(n) => Ok(n.to_string().into_bytes()),
        _ => Err(AuthError::Unsupported("non-string auth filter results")),
    }
}

/// pluggable.php::wp_salt.
pub fn wp_salt<C: AuthContext>(ctx: &mut C, scheme: &str) -> Result<Vec<u8>, AuthError> {
    let secrets = ctx.secrets().clone();
    let mut key = secrets.usable("SECRET_KEY").unwrap_or_default().to_vec();
    let mut salt = if scheme == "auth" {
        secrets.usable("SECRET_SALT").unwrap_or_default().to_vec()
    } else {
        Vec::new()
    };
    if matches!(scheme, "auth" | "secure_auth" | "logged_in" | "nonce") {
        for (kind, value) in [("KEY", &mut key), ("SALT", &mut salt)] {
            let name = format!("{}_{kind}", scheme.to_ascii_uppercase());
            match secrets.usable(&name) {
                Some(constant) => *value = constant.to_vec(),
                None if value.is_empty() => match ctx.stored_secret(&name.to_ascii_lowercase()) {
                    Some(stored) => *value = stored,
                    None => return Err(AuthError::Unsupported("generating missing salts")),
                },
                None => {}
            }
        }
    } else {
        if key.is_empty() {
            return Err(AuthError::Unsupported("secret_key stored in site options"));
        }
        salt = hmac_md5_hex(scheme.as_bytes(), &key).into_bytes();
    }
    let combined = [key, salt].concat();
    string(apply_filters(
        ctx,
        "salt",
        text(&combined),
        &[text(scheme.as_bytes())],
    ))
}

/// pluggable.php::wp_hash with the default md5 algorithm.
pub fn wp_hash<C: AuthContext>(
    ctx: &mut C,
    data: &[u8],
    scheme: &str,
) -> Result<String, AuthError> {
    let salt = wp_salt(ctx, scheme)?;
    Ok(hmac_md5_hex(data, &salt))
}

/// pluggable.php::wp_nonce_tick as the integral value PHP prints.
pub fn wp_nonce_tick<C: AuthContext>(ctx: &mut C, action: &Value) -> Result<i64, AuthError> {
    let life = apply_filters(
        ctx,
        "nonce_life",
        Value::Int(86_400),
        std::slice::from_ref(action),
    );
    let half = match life {
        Value::Int(n) if n > 0 && n % 2 == 0 => n / 2,
        _ => return Err(AuthError::Unsupported("non-even or non-integer nonce_life")),
    };
    let now = ctx.now();
    Ok(now.div_euclid(half) + i64::from(now.rem_euclid(half) != 0))
}

fn action_text(action: &Value) -> Result<Vec<u8>, AuthError> {
    match action {
        Value::Int(n) => Ok(n.to_string().into_bytes()),
        Value::String(s) => Ok(s.clone()),
        _ => Err(AuthError::Unsupported("non-scalar nonce actions")),
    }
}

fn nonce_uid<C: AuthContext>(ctx: &mut C, user_id: u64, action: &Value) -> Result<i64, AuthError> {
    let uid = i64::try_from(user_id).map_err(|_| AuthError::Unsupported("user IDs past i64"))?;
    if uid != 0 {
        return Ok(uid);
    }
    match apply_filters(
        ctx,
        "nonce_user_logged_out",
        Value::Int(0),
        std::slice::from_ref(action),
    ) {
        Value::Int(n) => Ok(n),
        _ => Err(AuthError::Unsupported("non-integer nonce_user_logged_out")),
    }
}

fn nonce_for<C: AuthContext>(
    ctx: &mut C,
    tick: i64,
    action: &[u8],
    uid: i64,
    token: &[u8],
) -> Result<Vec<u8>, AuthError> {
    let data = [
        tick.to_string().as_bytes(),
        b"|",
        action,
        b"|",
        uid.to_string().as_bytes(),
        b"|",
        token,
    ]
    .concat();
    let hash = wp_hash(ctx, &data, "nonce")?;
    // substr($hash, -12, 10) of a 32-character hex digest.
    Ok(hash.as_bytes()[20..30].to_vec())
}

/// pluggable.php::wp_create_nonce for the given current user and session token.
pub fn wp_create_nonce<C: AuthContext>(
    ctx: &mut C,
    action: &Value,
    user_id: u64,
    token: &[u8],
) -> Result<Vec<u8>, AuthError> {
    let uid = nonce_uid(ctx, user_id, action)?;
    let tick = wp_nonce_tick(ctx, action)?;
    nonce_for(ctx, tick, &action_text(action)?, uid, token)
}

/// pluggable.php::wp_verify_nonce: Some(1) or Some(2) when valid.
pub fn wp_verify_nonce<C: AuthContext>(
    ctx: &mut C,
    nonce: &[u8],
    action: &Value,
    user_id: u64,
    token: &[u8],
) -> Result<Option<i64>, AuthError> {
    let uid = nonce_uid(ctx, user_id, action)?;
    if nonce.is_empty() || nonce == b"0" {
        return Ok(None);
    }
    let tick = wp_nonce_tick(ctx, action)?;
    let action_bytes = action_text(action)?;
    for (age, tick) in [(1, tick), (2, tick - 1)] {
        let expected = nonce_for(ctx, tick, &action_bytes, uid, token)?;
        if constant_time_eq(&expected, nonce) {
            return Ok(Some(age));
        }
    }
    do_action(
        ctx,
        "wp_verify_nonce_failed",
        &[text(nonce), action.clone(), Value::Int(uid), text(token)],
    );
    Ok(None)
}

/// hash_equals.
pub fn constant_time_eq(known: &[u8], user: &[u8]) -> bool {
    if known.len() != user.len() {
        return false;
    }
    known
        .iter()
        .zip(user)
        .fold(0u8, |acc, (a, b)| acc | (a ^ b))
        == 0
}

/// The fields wp_parse_auth_cookie returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CookieElements {
    pub username: Vec<u8>,
    pub expiration: Vec<u8>,
    pub token: Vec<u8>,
    pub hmac: Vec<u8>,
    pub scheme: &'static str,
}
impl CookieElements {
    fn value(&self) -> Value {
        let mut array = PhpArray::new();
        for (key, value) in [
            ("username", text(&self.username)),
            ("expiration", text(&self.expiration)),
            ("token", text(&self.token)),
            ("hmac", text(&self.hmac)),
            ("scheme", text(self.scheme.as_bytes())),
        ] {
            array.insert(Key::from_bytes(key.as_bytes().to_vec()), value);
        }
        Value::Array(array)
    }
}

/// wp_parse_auth_cookie for an explicit cookie value.
pub fn wp_parse_auth_cookie(cookie: &[u8], scheme: &'static str) -> Option<CookieElements> {
    let parts: Vec<&[u8]> = cookie.split(|c| *c == b'|').collect();
    let [username, expiration, token, hmac] = parts.as_slice() else {
        return None;
    };
    Some(CookieElements {
        username: username.to_vec(),
        expiration: expiration.to_vec(),
        token: token.to_vec(),
        hmac: hmac.to_vec(),
        scheme,
    })
}

/// The user fields auth cookies sign.
#[derive(Debug, Clone)]
pub struct CookieUser {
    pub id: u64,
    pub login: Vec<u8>,
    pub pass: Vec<u8>,
}
fn pass_frag(pass: &[u8]) -> &[u8] {
    if pass.starts_with(b"$P$") || pass.starts_with(b"$2y$") {
        &pass[pass.len().min(8)..pass.len().min(12)]
    } else {
        &pass[pass.len().saturating_sub(4)..]
    }
}

fn cookie_hash<C: AuthContext>(
    ctx: &mut C,
    login: &[u8],
    pass: &[u8],
    expiration: &[u8],
    token: &[u8],
    scheme: &str,
) -> Result<String, AuthError> {
    let key_data = [login, b"|", pass_frag(pass), b"|", expiration, b"|", token].concat();
    let key = wp_hash(ctx, &key_data, scheme)?;
    Ok(hmac_sha256_hex(
        &[login, b"|", expiration, b"|", token].concat(),
        key.as_bytes(),
    ))
}

/// wp_generate_auth_cookie with an existing session token.
pub fn wp_generate_auth_cookie<C: AuthContext>(
    ctx: &mut C,
    user: &CookieUser,
    expiration: i64,
    scheme: &str,
    token: &[u8],
) -> Result<Vec<u8>, AuthError> {
    if token.is_empty() || token == b"0" {
        return Err(AuthError::Unsupported(
            "auth cookies without a session token",
        ));
    }
    let expiration_text = expiration.to_string();
    let hash = cookie_hash(
        ctx,
        &user.login,
        &user.pass,
        expiration_text.as_bytes(),
        token,
        scheme,
    )?;
    let cookie = [
        user.login.as_slice(),
        b"|",
        expiration_text.as_bytes(),
        b"|",
        token,
        b"|",
        hash.as_bytes(),
    ]
    .concat();
    let id = i64::try_from(user.id).map_err(|_| AuthError::Unsupported("user IDs past i64"))?;
    string(apply_filters(
        ctx,
        "auth_cookie",
        text(&cookie),
        &[
            Value::Int(id),
            Value::Int(expiration),
            text(scheme.as_bytes()),
            text(token),
        ],
    ))
}

/// Lookup of users and their session-token meta for cookie validation.
pub trait SessionStore {
    /// get_user_by('login', $login).
    fn user_by_login(&mut self, login: &[u8]) -> Result<Option<CookieUser>, AuthError>;
    /// The decoded `session_tokens` user meta (verifier => session array).
    fn session_tokens(&mut self, user_id: u64) -> Result<Value, AuthError>;
}

/// WP_User_Meta_Session_Tokens::verify (get_session over unexpired sessions).
pub fn verify_session<C: AuthContext + SessionStore>(
    ctx: &mut C,
    user_id: u64,
    token: &[u8],
) -> Result<bool, AuthError> {
    let verifier = sha256_hex(token);
    let sessions = match ctx.session_tokens(user_id)? {
        Value::Array(sessions) => sessions,
        // Non-array meta is treated as no sessions.
        _ => return Ok(false),
    };
    let now = ctx.now();
    let Some(session) = sessions.get(&Key::from_bytes(verifier.into_bytes())) else {
        return Ok(false);
    };
    // prepare_session: a bare integer is the legacy expiration format.
    let expiration = match session {
        Value::Int(_) | Value::String(_) => session.to_int(),
        Value::Array(fields) => fields
            .get(&Key::from_bytes(b"expiration".to_vec()))
            .map_or(0, Value::to_int),
        _ => return Ok(false),
    };
    Ok(expiration >= now)
}

/// pluggable.php::wp_validate_auth_cookie for an explicit cookie value.
/// Returns the user ID. `grace` adds the POST/Ajax hour of grace.
pub fn wp_validate_auth_cookie<C: AuthContext + SessionStore>(
    ctx: &mut C,
    cookie: &[u8],
    scheme: &'static str,
    grace: bool,
) -> Result<Option<u64>, AuthError> {
    Ok(validate_auth_cookie(ctx, cookie, scheme, grace)?.map(|(id, _)| id))
}

/// wp_validate_auth_cookie, also returning whether it set
/// `$GLOBALS['login_grace_period']` (the cookie expired within the grace).
fn validate_auth_cookie<C: AuthContext + SessionStore>(
    ctx: &mut C,
    cookie: &[u8],
    scheme: &'static str,
    grace: bool,
) -> Result<Option<(u64, bool)>, AuthError> {
    let Some(elements) = wp_parse_auth_cookie(cookie, scheme) else {
        do_action(
            ctx,
            "auth_cookie_malformed",
            &[text(cookie), text(scheme.as_bytes())],
        );
        return Ok(None);
    };
    let mut expired = Value::String(elements.expiration.clone()).to_int();
    if grace {
        expired = expired.saturating_add(3600);
    }
    if expired < ctx.now() {
        do_action(ctx, "auth_cookie_expired", &[elements.value()]);
        return Ok(None);
    }
    let Some(user) = ctx.user_by_login(&elements.username)? else {
        do_action(ctx, "auth_cookie_bad_username", &[elements.value()]);
        return Ok(None);
    };
    let hash = cookie_hash(
        ctx,
        &elements.username,
        &user.pass,
        &elements.expiration,
        &elements.token,
        scheme,
    )?;
    if !constant_time_eq(hash.as_bytes(), &elements.hmac) {
        do_action(ctx, "auth_cookie_bad_hash", &[elements.value()]);
        return Ok(None);
    }
    if !verify_session(ctx, user.id, &elements.token)? {
        do_action(ctx, "auth_cookie_bad_session_token", &[elements.value()]);
        return Ok(None);
    }
    // `$expiration < time()` (string-to-number comparison) sets the grace flag.
    let in_grace = Value::String(elements.expiration.clone()).to_int() < ctx.now();
    let mut user_value = PhpArray::new();
    user_value.insert(
        Key::from_bytes(b"ID".to_vec()),
        Value::Int(
            i64::try_from(user.id).map_err(|_| AuthError::Unsupported("user IDs past i64"))?,
        ),
    );
    do_action(
        ctx,
        "auth_cookie_valid",
        &[
            elements.value(),
            Value::Object {
                class: "WP_User".into(),
                properties: user_value,
            },
        ],
    );
    Ok(Some((user.id, in_grace)))
}

/// The default `determine_current_user` callbacks over plain HTTP:
/// wp_validate_auth_cookie (AUTH_COOKIE) at priority 10, then
/// wp_validate_logged_in_cookie at 20 outside the admin. Application-password
/// authentication (also at 20) only applies to Authorization headers, which
/// callers must refuse before calling this.
pub fn determine_current_user<C: AuthContext + SessionStore>(
    ctx: &mut C,
    auth_cookie: Option<&[u8]>,
    logged_in_cookie: Option<&[u8]>,
    is_admin: bool,
    grace: bool,
) -> Result<u64, AuthError> {
    Ok(determine_current_user_grace(ctx, auth_cookie, logged_in_cookie, is_admin, grace)?.0)
}

/// determine_current_user, also returning `$GLOBALS['login_grace_period']`.
pub fn determine_current_user_grace<C: AuthContext + SessionStore>(
    ctx: &mut C,
    auth_cookie: Option<&[u8]>,
    logged_in_cookie: Option<&[u8]>,
    is_admin: bool,
    grace: bool,
) -> Result<(u64, bool), AuthError> {
    determine_current_user_grace_scheme(ctx, auth_cookie, "auth", logged_in_cookie, is_admin, grace)
}

/// determine_current_user_grace with an explicit auth cookie scheme (`"auth"`
/// over plain HTTP, `"secure_auth"` over HTTPS).
pub fn determine_current_user_grace_scheme<C: AuthContext + SessionStore>(
    ctx: &mut C,
    auth_cookie: Option<&[u8]>,
    auth_scheme: &'static str,
    logged_in_cookie: Option<&[u8]>,
    is_admin: bool,
    grace: bool,
) -> Result<(u64, bool), AuthError> {
    let auth = auth_cookie.filter(|c| !c.is_empty() && *c != b"0");
    let user = match auth {
        Some(cookie) => validate_auth_cookie(ctx, cookie, auth_scheme, grace)?,
        None => {
            do_action(ctx, "auth_cookie_malformed", &[text(b""), text(b"")]);
            None
        }
    };
    let (cookie_uid, grace_used) = if let Some(found) = user {
        found
    } else {
        let logged_in = logged_in_cookie.filter(|c| !c.is_empty() && *c != b"0");
        match logged_in {
            Some(cookie) if !is_admin => {
                validate_auth_cookie(ctx, cookie, "logged_in", grace)?.unwrap_or((0, false))
            }
            _ => (0, false),
        }
    };
    if ctx
        .hooks()
        .has("determine_current_user", None, None)
        .to_bool()
    {
        let initial = if cookie_uid == 0 {
            Value::Bool(false)
        } else {
            Value::Int(cookie_uid as i64)
        };
        let filtered = apply_filters(ctx, "determine_current_user", initial, &[]);
        return Ok((filtered.to_int().max(0) as u64, grace_used));
    }
    Ok((cookie_uid, grace_used))
}

/// wp_get_session_token from the logged-in cookie.
pub fn session_token(logged_in_cookie: Option<&[u8]>) -> Vec<u8> {
    logged_in_cookie
        .filter(|c| !c.is_empty() && *c != b"0")
        .and_then(|c| wp_parse_auth_cookie(c, "logged_in"))
        .map(|e| e.token)
        .unwrap_or_default()
}

/// default-constants.php cookie names from the siteurl option.
pub struct CookieNames {
    pub hash: String,
    pub auth: String,
    pub secure_auth: String,
    pub logged_in: String,
}
impl CookieNames {
    pub fn new(siteurl: &[u8]) -> Self {
        use md5::Digest as _;
        let hash = hex(&Md5::digest(siteurl));
        Self {
            auth: format!("wordpress_{hash}"),
            secure_auth: format!("wordpress_sec_{hash}"),
            logged_in: format!("wordpress_logged_in_{hash}"),
            hash,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hmac_vectors() {
        // RFC 2104 / 4231 test vectors.
        assert_eq!(
            hmac_md5_hex(b"what do ya want for nothing?", b"Jefe"),
            "750c783e6ab0b503eaa86e310a5db738"
        );
        assert_eq!(
            hmac_sha256_hex(b"what do ya want for nothing?", b"Jefe"),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }
    #[test]
    fn parses_four_parts() {
        assert!(wp_parse_auth_cookie(b"a|1|t|h", "auth").is_some());
        assert!(wp_parse_auth_cookie(b"a|1|t", "auth").is_none());
        assert!(wp_parse_auth_cookie(b"a|1|t|h|x", "auth").is_none());
    }
}
