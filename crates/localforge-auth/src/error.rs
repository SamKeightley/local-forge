//! Structured authentication and OAuth 2.1 errors.

use thiserror::Error;

/// Convenience result alias for authentication operations.
pub type AuthResult<T> = Result<T, AuthError>;

/// Errors returned by OAuth 2.1 and Bearer token verification.
#[derive(Debug, Error)]
pub enum AuthError {
    /// The supplied OAuth client ID is unknown.
    #[error("unknown OAuth client_id")]
    InvalidClient,

    /// The requested redirect URI was not registered for this client.
    #[error("redirect_uri is not registered for this client")]
    InvalidRedirectUri,

    /// The OAuth request is missing required PKCE S256 or grant parameters.
    #[error("invalid OAuth request: {0}")]
    InvalidRequest(String),

    /// The user-entered local pairing code or Bearer token did not match.
    #[error("invalid approval pairing code")]
    InvalidPairingCode,

    /// The authorization code or refresh token is invalid, expired, or already used.
    #[error("invalid or expired grant")]
    InvalidGrant,

    /// The requested OAuth grant type is not supported.
    #[error("unsupported grant_type '{0}'")]
    UnsupportedGrantType(String),

    /// Internal synchronization lock failure.
    #[error("authentication store lock error")]
    LockError,
}

impl AuthError {
    /// Returns the RFC 6749 / OAuth 2.1 machine-readable `error` code string.
    pub const fn oauth_code(&self) -> &'static str {
        match self {
            Self::InvalidClient => "invalid_client",
            Self::InvalidRedirectUri | Self::InvalidRequest(_) => "invalid_request",
            Self::InvalidPairingCode => "access_denied",
            Self::InvalidGrant => "invalid_grant",
            Self::UnsupportedGrantType(_) => "unsupported_grant_type",
            Self::LockError => "server_error",
        }
    }
}
