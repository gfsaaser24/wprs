//! `PHPMailer\PHPMailer\OAuth` and `PHPMailer\PHPMailer\OAuthTokenProvider`
//! (`wp-includes/PHPMailer/OAuth.php`, `OAuthTokenProvider.php`).

use crate::phpmailer_lib::Thrown;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use wprs_php::{Key, PhpArray, Value};

pub type R<T> = Result<T, Thrown>;

/// `PHPMailer\PHPMailer\OAuthTokenProvider`.
pub trait OAuthTokenProvider {
    /// Generate a base64-encoded OAuth token ensuring that the access token has not expired.
    fn get_oauth64(&mut self) -> R<Vec<u8>>;
}

/// Minimal `League\OAuth2\Client\Grant\RefreshToken` value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefreshTokenGrant;

impl RefreshTokenGrant {
    pub fn name(&self) -> &'static str {
        "refresh_token"
    }
}

/// Minimal `League\OAuth2\Client\Token\AccessToken` value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessToken {
    pub token: Vec<u8>,
    pub expired: bool,
}

impl AccessToken {
    pub fn new(token: Vec<u8>, expired: bool) -> Self {
        Self { token, expired }
    }

    pub fn has_expired(&self) -> bool {
        self.expired
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.token
    }
}

/// Abstraction over `League\OAuth2\Client\Provider\AbstractProvider`.
pub trait OAuthProvider {
    fn get_access_token(
        &mut self,
        grant: RefreshTokenGrant,
        refresh_token: &[u8],
    ) -> R<AccessToken>;
}

/// `PHPMailer\PHPMailer\OAuth`.
pub struct OAuth<P: OAuthProvider> {
    pub provider: P,
    pub oauth_token: Option<AccessToken>,
    pub oauth_user_email: Vec<u8>,
    pub oauth_client_secret: Vec<u8>,
    pub oauth_client_id: Vec<u8>,
    pub oauth_refresh_token: Vec<u8>,
}

impl<P: OAuthProvider> OAuth<P> {
    /// `OAuth::__construct( $options )`.
    pub fn new(provider: P, options: &PhpArray) -> Self {
        let get = |k: &str| -> Vec<u8> {
            options
                .get(&Key::String(k.as_bytes().to_vec()))
                .map(Value::to_string_bytes)
                .unwrap_or_default()
        };
        Self {
            provider,
            oauth_token: None,
            oauth_user_email: get("userName"),
            oauth_client_secret: get("clientSecret"),
            oauth_client_id: get("clientId"),
            oauth_refresh_token: get("refreshToken"),
        }
    }

    /// `OAuth::getGrant()`.
    pub fn get_grant(&self) -> RefreshTokenGrant {
        RefreshTokenGrant
    }

    /// `OAuth::getToken()`.
    pub fn get_token(&mut self) -> R<AccessToken> {
        let grant = self.get_grant();
        let refresh = self.oauth_refresh_token.clone();
        self.provider.get_access_token(grant, &refresh)
    }
}

impl<P: OAuthProvider> OAuthTokenProvider for OAuth<P> {
    /// `OAuth::getOauth64()`.
    fn get_oauth64(&mut self) -> R<Vec<u8>> {
        let need_new = match &self.oauth_token {
            None => true,
            Some(tok) => tok.has_expired(),
        };
        if need_new {
            let tok = self.get_token()?;
            self.oauth_token = Some(tok);
        }
        let token_bytes = self
            .oauth_token
            .as_ref()
            .map(AccessToken::as_bytes)
            .unwrap_or_default();
        let mut raw =
            Vec::with_capacity(5 + self.oauth_user_email.len() + 13 + token_bytes.len() + 2);
        raw.extend_from_slice(b"user=");
        raw.extend_from_slice(&self.oauth_user_email);
        raw.extend_from_slice(b"\x01auth=Bearer ");
        raw.extend_from_slice(token_bytes);
        raw.extend_from_slice(b"\x01\x01");
        Ok(STANDARD.encode(&raw).into_bytes())
    }
}

/// A simple static/closure-free `OAuthTokenProvider` (for testing custom implementations
/// and `SMTP::authenticate(..., 'XOAUTH2', $oauth)`).
pub struct StaticOAuthProvider {
    pub result: R<Vec<u8>>,
}

impl OAuthTokenProvider for StaticOAuthProvider {
    fn get_oauth64(&mut self) -> R<Vec<u8>> {
        self.result.clone()
    }
}
