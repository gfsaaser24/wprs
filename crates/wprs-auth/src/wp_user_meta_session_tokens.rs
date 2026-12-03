//! Persistent WP_User_Meta_Session_Tokens creation; raw tokens remain client-side.
use crate::{
    cookie::{self, AuthContext, AuthError, SessionStore},
    pluggable,
};
use wprs_hooks::apply_filters;
use wprs_php::{Key, PhpArray, Value};

pub trait SessionWriter: SessionStore {
    fn save_sessions(&mut self, user_id: u64, sessions: Value) -> Result<(), AuthError>;
}
fn key(name: &[u8]) -> Key {
    Key::from_bytes(name.to_vec())
}

/// WP_Session_Tokens::create and WP_User_Meta_Session_Tokens::update_session.
pub fn create<C: AuthContext + SessionWriter>(
    ctx: &mut C,
    user_id: u64,
    expiration: i64,
    ip: Option<&[u8]>,
    user_agent: Option<&[u8]>,
) -> Result<Vec<u8>, AuthError> {
    if ctx
        .hooks()
        .has("session_token_manager", None, None)
        .to_bool()
    {
        return Err(AuthError::Unsupported("custom session token manager"));
    }
    let mut session = match apply_filters(
        ctx,
        "attach_session_information",
        Value::Array(PhpArray::new()),
        &[Value::Int(user_id as i64)],
    ) {
        Value::Array(fields) => fields,
        _ => return Err(AuthError::Unsupported("non-array session information")),
    };
    session.insert(key(b"expiration"), Value::Int(expiration));
    if let Some(ip) = ip.filter(|v| !v.is_empty() && *v != b"0") {
        session.insert(key(b"ip"), Value::String(ip.to_vec()));
    }
    if let Some(ua) = user_agent.filter(|v| !v.is_empty() && *v != b"0") {
        session.insert(key(b"ua"), Value::String(ua.to_vec()));
    }
    session.insert(key(b"login"), Value::Int(ctx.now()));
    let random = pluggable::generate_password(43)
        .map_err(|_| AuthError::Unsupported("secure random source unavailable"))?;
    let token = match apply_filters(
        ctx,
        "random_password",
        Value::String(random.into_bytes()),
        &[Value::Int(43), Value::Bool(false), Value::Bool(false)],
    ) {
        Value::String(token) if !token.is_empty() && token != b"0" => token,
        _ => return Err(AuthError::Unsupported("empty or non-string session token")),
    };
    let existing = match ctx.session_tokens(user_id)? {
        Value::Array(s) => s,
        _ => PhpArray::new(),
    };
    let mut sessions = PhpArray::new();
    for (verifier, old) in existing.iter() {
        let old = match old {
            Value::Int(expiration) => {
                let mut fields = PhpArray::new();
                fields.insert(key(b"expiration"), Value::Int(*expiration));
                Value::Array(fields)
            }
            Value::Array(_) => old.clone(),
            _ => return Err(AuthError::Unsupported("malformed stored session")),
        };
        let Value::Array(fields) = &old else {
            unreachable!()
        };
        if fields
            .get(&key(b"expiration"))
            .is_some_and(|v| v.to_int() >= ctx.now())
        {
            sessions.insert(verifier.clone(), old);
        }
    }
    sessions.insert(
        key(cookie::sha256_hex(&token).as_bytes()),
        Value::Array(session),
    );
    ctx.save_sessions(user_id, Value::Array(sessions))?;
    Ok(token)
}

/// WP_User_Meta_Session_Tokens::get_sessions: the stored sessions with
/// integer expirations made arrays (prepare_session) and expired ones removed
/// (is_still_valid), keyed by verifier.
pub fn get_sessions<C: AuthContext + SessionStore>(
    ctx: &mut C,
    user_id: u64,
) -> Result<PhpArray, AuthError> {
    if ctx
        .hooks()
        .has("session_token_manager", None, None)
        .to_bool()
    {
        return Err(AuthError::Unsupported("custom session token manager"));
    }
    let existing = match ctx.session_tokens(user_id)? {
        Value::Array(s) => s,
        _ => return Ok(PhpArray::new()),
    };
    let mut sessions = PhpArray::new();
    for (verifier, old) in existing.iter() {
        let old = match old {
            Value::Int(expiration) => {
                let mut fields = PhpArray::new();
                fields.insert(key(b"expiration"), Value::Int(*expiration));
                Value::Array(fields)
            }
            Value::Array(_) => old.clone(),
            _ => return Err(AuthError::Unsupported("malformed stored session")),
        };
        let Value::Array(fields) = &old else {
            unreachable!()
        };
        if fields
            .get(&key(b"expiration"))
            .is_some_and(|v| v.to_int() >= ctx.now())
        {
            sessions.insert(verifier.clone(), old);
        }
    }
    Ok(sessions)
}

/// WP_User_Meta_Session_Tokens::update_session( $verifier, $session ) and
/// update_sessions: an empty result deletes the meta (save_sessions is
/// given an empty array).
pub fn update_session<C: AuthContext + SessionWriter>(
    ctx: &mut C,
    user_id: u64,
    verifier: &[u8],
    session: Option<Value>,
) -> Result<(), AuthError> {
    let mut sessions = get_sessions(ctx, user_id)?;
    match session {
        Some(session) => {
            sessions.insert(key(verifier), session);
        }
        None => {
            sessions.remove(&key(verifier));
        }
    }
    ctx.save_sessions(user_id, Value::Array(sessions))
}

/// WP_Session_Tokens::destroy_all via destroy_all_sessions:
/// update_sessions( array() ), which deletes the meta.
pub fn destroy_all<C: AuthContext + SessionWriter>(
    ctx: &mut C,
    user_id: u64,
) -> Result<(), AuthError> {
    if ctx
        .hooks()
        .has("session_token_manager", None, None)
        .to_bool()
    {
        return Err(AuthError::Unsupported("custom session token manager"));
    }
    ctx.save_sessions(user_id, Value::Array(PhpArray::new()))
}

/// `WP_User_Meta_Session_Tokens::prepare_session( $session )`.
pub fn prepare_session(session: Value) -> Value {
    if let Value::Int(expiration) = session {
        let mut fields = PhpArray::new();
        fields.insert(key(b"expiration"), Value::Int(expiration));
        return Value::Array(fields);
    }
    session
}

/// `WP_User_Meta_Session_Tokens::update_sessions( $sessions )`.
pub fn update_sessions<C: AuthContext + SessionWriter>(
    ctx: &mut C,
    user_id: u64,
    sessions: PhpArray,
) -> Result<(), AuthError> {
    ctx.save_sessions(user_id, Value::Array(sessions))
}

/// `WP_User_Meta_Session_Tokens::destroy_other_sessions( $verifier )`.
pub fn destroy_other_sessions<C: AuthContext + SessionWriter>(
    ctx: &mut C,
    user_id: u64,
    verifier: &[u8],
) -> Result<(), AuthError> {
    let sessions = get_sessions(ctx, user_id)?;
    let kept = sessions.get(&key(verifier)).cloned().unwrap_or(Value::Null);
    let mut next = PhpArray::new();
    next.insert(key(verifier), kept);
    update_sessions(ctx, user_id, next)
}

/// WP_Session_Tokens::destroy( $token ) via
/// WP_User_Meta_Session_Tokens::update_session( $verifier, null ): the stored
/// sessions are normalized (integer expirations become arrays), expired ones
/// pruned and the verifier removed; removing the last one deletes the meta.
pub fn destroy<C: AuthContext + SessionWriter>(
    ctx: &mut C,
    user_id: u64,
    token: &[u8],
) -> Result<(), AuthError> {
    let verifier = cookie::sha256_hex(token);
    update_session(ctx, user_id, verifier.as_bytes(), None)
}

/// `WP_Session_Tokens` (backed by `WP_User_Meta_Session_Tokens`).
#[derive(Debug, Clone, Copy)]
pub struct SessionTokens {
    pub user_id: u64,
}

impl SessionTokens {
    /// `WP_Session_Tokens::__construct( $user_id )`.
    pub fn new(user_id: u64) -> Self {
        Self { user_id }
    }

    /// `WP_Session_Tokens::get_instance( $user_id )` with `session_token_manager` filter.
    pub fn get_instance<C: AuthContext>(ctx: &mut C, user_id: u64) -> Result<Self, AuthError> {
        let manager = apply_filters(
            ctx,
            "session_token_manager",
            Value::String(b"WP_User_Meta_Session_Tokens".to_vec()),
            &[],
        );
        match manager {
            Value::String(name) if name == b"WP_User_Meta_Session_Tokens" => Ok(Self::new(user_id)),
            _ => Err(AuthError::Unsupported("custom session token manager")),
        }
    }

    /// `WP_Session_Tokens::hash_token( $token )`.
    pub fn hash_token(token: &[u8]) -> String {
        cookie::sha256_hex(token)
    }

    /// `WP_Session_Tokens::is_still_valid( $session )`.
    pub fn is_still_valid<C: AuthContext>(ctx: &C, session: &Value) -> bool {
        match session {
            Value::Array(fields) => fields
                .get(&key(b"expiration"))
                .is_some_and(|v| v.to_int() >= ctx.now()),
            _ => false,
        }
    }

    /// `WP_Session_Tokens::get_sessions()`.
    pub fn get_sessions<C: AuthContext + SessionStore>(
        &self,
        ctx: &mut C,
    ) -> Result<PhpArray, AuthError> {
        get_sessions(ctx, self.user_id)
    }

    /// `WP_Session_Tokens::get_session( $verifier )`.
    pub fn get_session<C: AuthContext + SessionStore>(
        &self,
        ctx: &mut C,
        verifier: &[u8],
    ) -> Result<Option<Value>, AuthError> {
        let sessions = self.get_sessions(ctx)?;
        Ok(sessions.get(&key(verifier)).cloned())
    }

    /// `WP_Session_Tokens::get( $token )`.
    pub fn get<C: AuthContext + SessionStore>(
        &self,
        ctx: &mut C,
        token: &[u8],
    ) -> Result<Option<Value>, AuthError> {
        let verifier = Self::hash_token(token);
        self.get_session(ctx, verifier.as_bytes())
    }

    /// `WP_Session_Tokens::verify( $token )`.
    pub fn verify<C: AuthContext + SessionStore>(
        &self,
        ctx: &mut C,
        token: &[u8],
    ) -> Result<bool, AuthError> {
        Ok(self.get(ctx, token)?.is_some())
    }

    /// `WP_Session_Tokens::update_session( $verifier, $session = null )`.
    pub fn update_session<C: AuthContext + SessionWriter>(
        &self,
        ctx: &mut C,
        verifier: &[u8],
        session: Option<Value>,
    ) -> Result<(), AuthError> {
        update_session(ctx, self.user_id, verifier, session)
    }

    /// `WP_Session_Tokens::update( $token, $session )`.
    pub fn update<C: AuthContext + SessionWriter>(
        &self,
        ctx: &mut C,
        token: &[u8],
        session: Value,
    ) -> Result<(), AuthError> {
        let verifier = Self::hash_token(token);
        self.update_session(ctx, verifier.as_bytes(), Some(session))
    }

    /// `WP_Session_Tokens::destroy( $token )`.
    pub fn destroy<C: AuthContext + SessionWriter>(
        &self,
        ctx: &mut C,
        token: &[u8],
    ) -> Result<(), AuthError> {
        let verifier = Self::hash_token(token);
        self.update_session(ctx, verifier.as_bytes(), None)
    }

    /// `WP_Session_Tokens::destroy_other_sessions( $verifier )`.
    pub fn destroy_other_sessions<C: AuthContext + SessionWriter>(
        &self,
        ctx: &mut C,
        verifier: &[u8],
    ) -> Result<(), AuthError> {
        destroy_other_sessions(ctx, self.user_id, verifier)
    }

    /// `WP_Session_Tokens::destroy_others( $token_to_keep )`.
    pub fn destroy_others<C: AuthContext + SessionWriter>(
        &self,
        ctx: &mut C,
        token_to_keep: &[u8],
    ) -> Result<(), AuthError> {
        let verifier = Self::hash_token(token_to_keep);
        if self.get_session(ctx, verifier.as_bytes())?.is_some() {
            self.destroy_other_sessions(ctx, verifier.as_bytes())
        } else {
            self.destroy_all_sessions(ctx)
        }
    }

    /// `WP_Session_Tokens::destroy_all_sessions()`.
    pub fn destroy_all_sessions<C: AuthContext + SessionWriter>(
        &self,
        ctx: &mut C,
    ) -> Result<(), AuthError> {
        destroy_all(ctx, self.user_id)
    }

    /// `WP_Session_Tokens::destroy_all()`.
    pub fn destroy_all<C: AuthContext + SessionWriter>(
        &self,
        ctx: &mut C,
    ) -> Result<(), AuthError> {
        self.destroy_all_sessions(ctx)
    }

    /// `WP_Session_Tokens::get_all()`.
    pub fn get_all<C: AuthContext + SessionStore>(
        &self,
        ctx: &mut C,
    ) -> Result<PhpArray, AuthError> {
        let sessions = self.get_sessions(ctx)?;
        let mut out = PhpArray::new();
        for (i, (_, v)) in sessions.iter().enumerate() {
            out.insert(Key::Int(i as i64), v.clone());
        }
        Ok(out)
    }

    /// `WP_Session_Tokens::drop_sessions()` (base no-op).
    pub fn drop_sessions() {}

    /// `WP_Session_Tokens::destroy_all_for_all_users()` with `session_token_manager` filter.
    pub fn destroy_all_for_all_users<C, F>(ctx: &mut C, drop_all: F) -> Result<(), AuthError>
    where
        C: AuthContext,
        F: FnOnce(&mut C) -> Result<(), AuthError>,
    {
        let manager = apply_filters(
            ctx,
            "session_token_manager",
            Value::String(b"WP_User_Meta_Session_Tokens".to_vec()),
            &[],
        );
        match manager {
            Value::String(name) if name == b"WP_User_Meta_Session_Tokens" => drop_all(ctx),
            _ => Err(AuthError::Unsupported("custom session token manager")),
        }
    }
}
