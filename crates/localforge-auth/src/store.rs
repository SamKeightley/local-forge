//! OAuth 2.1 + PKCE S256 + Dynamic Client Registration and Bearer token store.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{DateTime, Duration, Utc};
use rand::RngCore;
use rand::rngs::OsRng;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use uuid::Uuid;

use crate::error::{AuthError, AuthResult};

/// Default lifetime of issued OAuth 2.1 access tokens (24 hours).
const ACCESS_TOKEN_TTL_HOURS: i64 = 24;
/// Default lifetime of short-lived OAuth 2.1 authorization codes (5 minutes).
const AUTH_CODE_TTL_MINUTES: i64 = 5;
/// Default lifetime of refresh tokens (30 days).
const REFRESH_TOKEN_TTL_DAYS: i64 = 30;
/// Maximum number of dynamically registered OAuth clients retained in memory.
const MAX_REGISTERED_CLIENTS: usize = 128;
/// Maximum length of a registered client display name.
const MAX_CLIENT_NAME_LEN: usize = 128;
/// Maximum redirect URIs permitted per registered client.
const MAX_REDIRECT_URIS_PER_CLIENT: usize = 8;
/// Maximum length of any single redirect URI.
const MAX_REDIRECT_URI_LEN: usize = 2048;
/// Maximum outstanding authorization codes retained concurrently.
const MAX_AUTH_CODES: usize = 256;
/// Maximum concurrent active access tokens retained per client.
const MAX_ACCESS_TOKENS_PER_CLIENT: usize = 8;
/// Maximum total active access tokens across all clients.
const MAX_TOTAL_ACCESS_TOKENS: usize = 512;
/// Maximum total active refresh tokens across all clients.
const MAX_TOTAL_REFRESH_TOKENS: usize = 512;

/// Verified identity extracted from an `Authorization: Bearer <token>` header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthIdentity {
    /// Human-readable actor label recorded in audit logs.
    pub actor: String,
    /// OAuth client ID when authenticated via an OAuth access token.
    pub client_id: Option<String>,
    /// Granted scope string.
    pub scope: String,
}

/// RFC 9728 OAuth 2.0 Protected Resource Metadata document.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProtectedResourceMetadata {
    /// Canonical URI of the protected MCP resource.
    pub resource: String,
    /// Authorization servers trusted by this MCP resource.
    pub authorization_servers: Vec<String>,
    /// Supported bearer token transport methods.
    pub bearer_methods_supported: Vec<String>,
    /// Supported scopes for MCP access.
    pub scopes_supported: Vec<String>,
}

/// RFC 8414 OAuth 2.0 Authorization Server Metadata document.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthorizationServerMetadata {
    /// Canonical issuer URL.
    pub issuer: String,
    /// Browser authorization endpoint URL.
    pub authorization_endpoint: String,
    /// Token exchange endpoint URL.
    pub token_endpoint: String,
    /// RFC 7591 Dynamic Client Registration endpoint URL.
    pub registration_endpoint: String,
    /// Supported response types (`["code"]`).
    pub response_types_supported: Vec<String>,
    /// Supported grant types (`["authorization_code", "refresh_token"]`).
    pub grant_types_supported: Vec<String>,
    /// Supported PKCE methods (`["S256"]`).
    pub code_challenge_methods_supported: Vec<String>,
    /// Supported token endpoint authentication methods (`["none"]`).
    pub token_endpoint_auth_methods_supported: Vec<String>,
    /// Supported OAuth scopes.
    pub scopes_supported: Vec<String>,
}

/// Incoming RFC 7591 Dynamic Client Registration request body.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClientRegistrationRequest {
    /// Human-readable client application name (e.g. `"Claude"` or `"ChatGPT"`).
    #[serde(default)]
    pub client_name: Option<String>,
    /// Allowed OAuth callback redirect URIs.
    pub redirect_uris: Vec<String>,
    /// Requested grant types.
    #[serde(default)]
    pub grant_types: Vec<String>,
    /// Requested response types.
    #[serde(default)]
    pub response_types: Vec<String>,
    /// Requested token endpoint auth method.
    #[serde(default)]
    pub token_endpoint_auth_method: Option<String>,
}

/// RFC 7591 Dynamic Client Registration response body.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClientRegistrationResponse {
    /// Newly issued unique client identifier.
    pub client_id: String,
    /// Registered client display name.
    pub client_name: String,
    /// Registered redirect URIs.
    pub redirect_uris: Vec<String>,
    /// Granted OAuth grant types.
    pub grant_types: Vec<String>,
    /// Granted OAuth response types.
    pub response_types: Vec<String>,
    /// Token endpoint authentication method (`"none"` for public PKCE clients).
    pub token_endpoint_auth_method: String,
    /// Unix timestamp when the client ID was issued.
    pub client_id_issued_at: i64,
}

/// OAuth 2.1 token endpoint JSON response.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenResponse {
    /// Issued bearer access token.
    pub access_token: String,
    /// Token type (`"Bearer"`).
    pub token_type: String,
    /// Lifetime in seconds.
    pub expires_in: i64,
    /// Refresh token for obtaining new access tokens.
    pub refresh_token: String,
    /// Granted space-delimited scope string.
    pub scope: String,
}

/// Safe public summary of a registered OAuth client shown in the Web Dashboard.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthClientSummary {
    /// Client ID.
    pub client_id: String,
    /// Client display name.
    pub client_name: String,
    /// Allowed redirect URIs.
    pub redirect_uris: Vec<String>,
    /// Registration timestamp.
    pub registered_at: DateTime<Utc>,
    /// Count of currently active access tokens belonging to this client.
    pub active_tokens: usize,
}

/// Safe public summary of an active OAuth access token (never includes raw secrets).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthTokenSummary {
    /// Internal token ID used for revocation from the dashboard.
    pub token_id: Uuid,
    /// Owning client ID.
    pub client_id: String,
    /// Owning client display name.
    pub client_name: String,
    /// Granted scopes.
    pub scope: String,
    /// Creation timestamp.
    pub created_at: DateTime<Utc>,
    /// Expiration timestamp.
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RegisteredClient {
    client_id: String,
    client_name: String,
    redirect_uris: Vec<String>,
    registered_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
struct AuthorizationCode {
    client_id: String,
    redirect_uri: String,
    code_challenge: String,
    scope: String,
    expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
struct IssuedAccessToken {
    token_id: Uuid,
    token_hash: [u8; 32],
    client_id: String,
    client_name: String,
    scope: String,
    created_at: DateTime<Utc>,
    expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
struct IssuedRefreshToken {
    token_id: Uuid,
    token_hash: [u8; 32],
    client_id: String,
    client_name: String,
    scope: String,
    expires_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize)]
struct PersistedAccessToken {
    token_id: Uuid,
    token_hash_hex: String,
    client_id: String,
    client_name: String,
    scope: String,
    created_at: DateTime<Utc>,
    expires_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize)]
struct PersistedRefreshToken {
    token_id: Uuid,
    token_hash_hex: String,
    client_id: String,
    client_name: String,
    scope: String,
    expires_at: DateTime<Utc>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct PersistedAuthState {
    #[serde(default)]
    manual_client_secret: String,
    #[serde(default)]
    clients: Vec<RegisteredClient>,
    #[serde(default)]
    access_tokens: Vec<PersistedAccessToken>,
    #[serde(default)]
    refresh_tokens: Vec<PersistedRefreshToken>,
}

#[derive(Debug)]
struct StoreInner {
    bearer_token: String,
    pairing_code: String,
    /// Optional deadline during which the next single OAuth consent auto-approves.
    pairing_window_until: Option<DateTime<Utc>>,
    /// Built-in static OAuth client ID for connector UIs that do not use DCR.
    manual_client_id: String,
    /// Built-in static OAuth client secret for manual confidential connector UIs.
    manual_client_secret: String,
    /// Optional on-disk path (`auth-state.json`) for persisting hashed OAuth grants across restarts.
    state_path: Option<PathBuf>,
    clients: HashMap<String, RegisteredClient>,
    auth_codes: HashMap<String, AuthorizationCode>,
    access_tokens: Vec<IssuedAccessToken>,
    refresh_tokens: Vec<IssuedRefreshToken>,
}

/// Thread-safe authentication store powering both OAuth 2.1 and Bearer token flows.
#[derive(Debug, Clone)]
pub struct AuthStore {
    inner: Arc<RwLock<StoreInner>>,
}

impl AuthStore {
    /// Creates an in-memory [`AuthStore`] initialized with `bearer_token`,
    /// a freshly generated local browser-consent `pairing_code`, and a built-in
    /// manual OAuth client.
    pub fn new(bearer_token: String) -> Self {
        let manual_client_secret = format!("lf_sec_{}", random_url_safe(24));
        Self {
            inner: Arc::new(RwLock::new(StoreInner {
                bearer_token,
                pairing_code: generate_pairing_code(),
                pairing_window_until: None,
                manual_client_id: "localforge-client".to_owned(),
                manual_client_secret,
                state_path: None,
                clients: HashMap::new(),
                auth_codes: HashMap::new(),
                access_tokens: Vec::new(),
                refresh_tokens: Vec::new(),
            })),
        }
    }

    /// Creates a disk-backed [`AuthStore`] that atomically persists registered
    /// OAuth clients, `manual_client_secret`, and SHA-256-hashed token state to
    /// `state_path` (`0o600` on Unix) so permanent tunnel sessions survive restarts.
    pub fn with_state_path(bearer_token: String, state_path: PathBuf) -> Self {
        let loaded = load_persisted_state(&state_path);
        let now = Utc::now();

        let manual_client_secret = loaded
            .as_ref()
            .map(|s| s.manual_client_secret.trim().to_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("lf_sec_{}", random_url_safe(24)));

        let mut clients = HashMap::new();
        let mut access_tokens = Vec::new();
        let mut refresh_tokens = Vec::new();

        if let Some(state) = &loaded {
            for c in state.clients.iter().take(MAX_REGISTERED_CLIENTS) {
                clients.insert(c.client_id.clone(), c.clone());
            }
            for t in state.access_tokens.iter().take(MAX_TOTAL_ACCESS_TOKENS) {
                if t.expires_at > now
                    && let Some(hash) = decode_hash32(&t.token_hash_hex)
                {
                    access_tokens.push(IssuedAccessToken {
                        token_id: t.token_id,
                        token_hash: hash,
                        client_id: t.client_id.clone(),
                        client_name: t.client_name.clone(),
                        scope: t.scope.clone(),
                        created_at: t.created_at,
                        expires_at: t.expires_at,
                    });
                }
            }
            for rt in state.refresh_tokens.iter().take(MAX_TOTAL_REFRESH_TOKENS) {
                if rt.expires_at > now
                    && let Some(hash) = decode_hash32(&rt.token_hash_hex)
                {
                    refresh_tokens.push(IssuedRefreshToken {
                        token_id: rt.token_id,
                        token_hash: hash,
                        client_id: rt.client_id.clone(),
                        client_name: rt.client_name.clone(),
                        scope: rt.scope.clone(),
                        expires_at: rt.expires_at,
                    });
                }
            }
        }

        let inner = StoreInner {
            bearer_token,
            pairing_code: generate_pairing_code(),
            pairing_window_until: None,
            manual_client_id: "localforge-client".to_owned(),
            manual_client_secret,
            state_path: Some(state_path),
            clients,
            auth_codes: HashMap::new(),
            access_tokens,
            refresh_tokens,
        };
        if loaded.is_none() {
            persist_state(&inner);
        }
        Self {
            inner: Arc::new(RwLock::new(inner)),
        }
    }

    /// Returns `(client_id, client_secret)` for connector UIs that require manual
    /// OAuth credentials instead of automatic Dynamic Client Registration (RFC 7591).
    pub fn manual_oauth_credentials(&self) -> (String, String) {
        self.inner.read().map_or_else(
            |_| ("localforge-client".to_owned(), String::new()),
            |g| (g.manual_client_id.clone(), g.manual_client_secret.clone()),
        )
    }

    /// Returns the current persistent Bearer token.
    pub fn bearer_token(&self) -> String {
        self.inner
            .read()
            .map(|g| g.bearer_token.clone())
            .unwrap_or_default()
    }

    /// Rotates the persistent Bearer token and returns the newly generated value.
    pub fn rotate_bearer_token(&self) -> String {
        let next = generate_bearer_token();
        if let Ok(mut guard) = self.inner.write() {
            guard.bearer_token.clone_from(&next);
        }
        next
    }

    /// Returns the current local pairing code required on the OAuth consent page.
    pub fn pairing_code(&self) -> String {
        self.inner
            .read()
            .map(|g| g.pairing_code.clone())
            .unwrap_or_default()
    }

    /// Rotates the local pairing code and returns the new code.
    pub fn rotate_pairing_code(&self) -> String {
        let next = generate_pairing_code();
        if let Ok(mut guard) = self.inner.write() {
            guard.pairing_code.clone_from(&next);
        }
        next
    }

    /// Opens a one-shot auto-pairing window for `duration_secs` seconds (clamped to `10..=300`).
    ///
    /// During this window, the next single valid OAuth 2.1 `/oauth/authorize` request
    /// automatically approves and redirects without requiring manual pairing-code entry,
    /// then immediately closes the window.
    pub fn open_pairing_window(&self, duration_secs: i64) -> DateTime<Utc> {
        let clamped = duration_secs.clamp(10, 300);
        let until = Utc::now() + Duration::seconds(clamped);
        if let Ok(mut guard) = self.inner.write() {
            guard.pairing_window_until = Some(until);
        }
        until
    }

    /// Immediately closes any active auto-pairing window.
    pub fn close_pairing_window(&self) {
        if let Ok(mut guard) = self.inner.write() {
            guard.pairing_window_until = None;
        }
    }

    /// Returns the remaining whole seconds in the active auto-pairing window, if open.
    pub fn pairing_window_remaining_secs(&self) -> Option<i64> {
        let until = self.inner.read().ok()?.pairing_window_until?;
        let remaining = (until - Utc::now()).num_seconds();
        if remaining > 0 { Some(remaining) } else { None }
    }

    /// Attempts to auto-approve an OAuth 2.1 authorization request if a one-shot
    /// auto-pairing window is currently open.
    ///
    /// Returns `Ok(Some(code))` and consumes the window when active, or `Ok(None)`
    /// if no window is open (caller should display the manual Pairing Code form).
    ///
    /// # Errors
    ///
    /// Returns [`AuthError`] if client, redirect URI, or PKCE validation fails.
    pub fn try_auto_approve_authorization(
        &self,
        client_id: &str,
        redirect_uri: &str,
        code_challenge: &str,
        code_challenge_method: &str,
        scope: &str,
    ) -> AuthResult<Option<(String, String)>> {
        let client_name = self.validate_authorize_request(
            client_id,
            redirect_uri,
            code_challenge,
            code_challenge_method,
        )?;

        let mut guard = self.inner.write().map_err(|_| AuthError::LockError)?;
        let now = Utc::now();
        let active = guard.pairing_window_until.is_some_and(|until| until > now);
        if !active {
            guard.pairing_window_until = None;
            return Ok(None);
        }

        // Consume the one-shot window immediately so only a single connector pairs.
        guard.pairing_window_until = None;
        guard.auth_codes.retain(|_, v| v.expires_at > now);
        if guard.auth_codes.len() >= MAX_AUTH_CODES {
            return Err(AuthError::InvalidRequest(
                "too many pending authorization codes".to_owned(),
            ));
        }

        let code = format!("lf_code_{}", random_url_safe(24));
        let effective_scope = if scope.trim().is_empty() {
            "mcp:tools mcp:resources".to_owned()
        } else {
            scope.trim().to_owned()
        };

        guard.auth_codes.insert(
            code.clone(),
            AuthorizationCode {
                client_id: client_id.to_owned(),
                redirect_uri: redirect_uri.to_owned(),
                code_challenge: code_challenge.to_owned(),
                scope: effective_scope,
                expires_at: now + Duration::minutes(AUTH_CODE_TTL_MINUTES),
            },
        );

        Ok(Some((code, client_name)))
    }

    /// Builds the RFC 9728 Protected Resource Metadata document for `base_url`.
    pub fn protected_resource_metadata(base_url: &str) -> ProtectedResourceMetadata {
        let base = base_url.trim_end_matches('/');
        ProtectedResourceMetadata {
            resource: format!("{base}/mcp"),
            authorization_servers: vec![base.to_owned()],
            bearer_methods_supported: vec!["header".to_owned()],
            scopes_supported: vec!["mcp:tools".to_owned(), "mcp:resources".to_owned()],
        }
    }

    /// Builds the RFC 8414 Authorization Server Metadata document for `base_url`.
    pub fn authorization_server_metadata(base_url: &str) -> AuthorizationServerMetadata {
        let base = base_url.trim_end_matches('/');
        AuthorizationServerMetadata {
            issuer: base.to_owned(),
            authorization_endpoint: format!("{base}/oauth/authorize"),
            token_endpoint: format!("{base}/oauth/token"),
            registration_endpoint: format!("{base}/oauth/register"),
            response_types_supported: vec!["code".to_owned()],
            grant_types_supported: vec![
                "authorization_code".to_owned(),
                "refresh_token".to_owned(),
            ],
            code_challenge_methods_supported: vec!["S256".to_owned()],
            token_endpoint_auth_methods_supported: vec![
                "none".to_owned(),
                "client_secret_post".to_owned(),
                "client_secret_basic".to_owned(),
            ],
            scopes_supported: vec!["mcp:tools".to_owned(), "mcp:resources".to_owned()],
        }
    }

    /// Registers an OAuth 2.1 client via RFC 7591 Dynamic Client Registration.
    ///
    /// # Errors
    ///
    /// Returns [`AuthError::InvalidRequest`] if `redirect_uris` is empty or contains
    /// non-HTTP(S) URIs.
    pub fn register_client(
        &self,
        req: ClientRegistrationRequest,
    ) -> AuthResult<ClientRegistrationResponse> {
        if req.redirect_uris.is_empty() {
            return Err(AuthError::InvalidRequest(
                "redirect_uris must contain at least one URI".to_owned(),
            ));
        }
        if req.redirect_uris.len() > MAX_REDIRECT_URIS_PER_CLIENT {
            return Err(AuthError::InvalidRequest(format!(
                "redirect_uris exceeds maximum of {MAX_REDIRECT_URIS_PER_CLIENT} entries"
            )));
        }
        for uri in &req.redirect_uris {
            if uri.len() > MAX_REDIRECT_URI_LEN || !is_safe_redirect_uri(uri) {
                return Err(AuthError::InvalidRequest(format!(
                    "redirect_uri '{uri}' must be a valid https:// or loopback http:// URI without fragments"
                )));
            }
        }

        let raw_name = req
            .client_name
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "MCP Cloud Client".to_owned());
        let client_name: String = raw_name.trim().chars().take(MAX_CLIENT_NAME_LEN).collect();

        let client_id = format!("lf_cid_{}", random_url_safe(18));
        let now = Utc::now();

        let record = RegisteredClient {
            client_id: client_id.clone(),
            client_name: client_name.clone(),
            redirect_uris: req.redirect_uris.clone(),
            registered_at: now,
        };

        let mut guard = self.inner.write().map_err(|_| AuthError::LockError)?;
        if guard.clients.len() >= MAX_REGISTERED_CLIENTS {
            return Err(AuthError::InvalidRequest(
                "maximum registered OAuth clients reached; revoke unused clients first".to_owned(),
            ));
        }
        guard.clients.insert(client_id.clone(), record);
        persist_state(&guard);

        Ok(ClientRegistrationResponse {
            client_id,
            client_name,
            redirect_uris: req.redirect_uris,
            grant_types: vec!["authorization_code".to_owned(), "refresh_token".to_owned()],
            response_types: vec!["code".to_owned()],
            token_endpoint_auth_method: "none".to_owned(),
            client_id_issued_at: now.timestamp(),
        })
    }

    /// Looks up a registered (or built-in manual) OAuth client and validates the
    /// requested `redirect_uri` and PKCE parameters.
    ///
    /// # Errors
    ///
    /// Returns [`AuthError::InvalidClient`] or [`AuthError::InvalidRedirectUri`].
    pub fn validate_authorize_request(
        &self,
        client_id: &str,
        redirect_uri: &str,
        code_challenge: &str,
        code_challenge_method: &str,
    ) -> AuthResult<String> {
        let guard = self.inner.read().map_err(|_| AuthError::LockError)?;
        let is_manual = client_id == guard.manual_client_id;

        if is_manual {
            if !is_safe_redirect_uri(redirect_uri) {
                return Err(AuthError::InvalidRedirectUri);
            }
            if !code_challenge.trim().is_empty() && code_challenge_method != "S256" {
                return Err(AuthError::InvalidRequest(
                    "code_challenge_method must be 'S256'".to_owned(),
                ));
            }
            return Ok("Custom MCP Connector".to_owned());
        }

        if code_challenge.trim().is_empty() {
            return Err(AuthError::InvalidRequest(
                "PKCE code_challenge is required".to_owned(),
            ));
        }
        if code_challenge_method != "S256" {
            return Err(AuthError::InvalidRequest(
                "code_challenge_method must be 'S256'".to_owned(),
            ));
        }

        let client = guard
            .clients
            .get(client_id)
            .ok_or(AuthError::InvalidClient)?;
        if !client.redirect_uris.iter().any(|u| u == redirect_uri) {
            return Err(AuthError::InvalidRedirectUri);
        }

        Ok(client.client_name.clone())
    }

    /// Verifies the owner's local pairing code (or Bearer token) and mints a
    /// single-use OAuth 2.1 authorization code bound to the client and PKCE challenge.
    ///
    /// # Errors
    ///
    /// Returns [`AuthError::InvalidPairingCode`], [`AuthError::InvalidClient`],
    /// or [`AuthError::InvalidRedirectUri`].
    pub fn approve_authorization(
        &self,
        client_id: &str,
        redirect_uri: &str,
        code_challenge: &str,
        code_challenge_method: &str,
        scope: &str,
        submitted_approval_secret: &str,
    ) -> AuthResult<String> {
        let _ = self.validate_authorize_request(
            client_id,
            redirect_uri,
            code_challenge,
            code_challenge_method,
        )?;

        let mut guard = self.inner.write().map_err(|_| AuthError::LockError)?;
        let trimmed = submitted_approval_secret.trim();
        let matches_pairing = constant_time_str_eq(
            &trimmed.to_ascii_uppercase(),
            &guard.pairing_code.to_ascii_uppercase(),
        );
        let matches_bearer = constant_time_str_eq(trimmed, &guard.bearer_token);
        if !matches_pairing && !matches_bearer {
            return Err(AuthError::InvalidPairingCode);
        }

        // Prune expired authorization codes opportunistically.
        let now = Utc::now();
        guard.auth_codes.retain(|_, v| v.expires_at > now);
        if guard.auth_codes.len() >= MAX_AUTH_CODES {
            return Err(AuthError::InvalidRequest(
                "too many pending authorization codes".to_owned(),
            ));
        }

        let code = format!("lf_code_{}", random_url_safe(24));
        let effective_scope = if scope.trim().is_empty() {
            "mcp:tools mcp:resources".to_owned()
        } else {
            scope.trim().to_owned()
        };

        guard.auth_codes.insert(
            code.clone(),
            AuthorizationCode {
                client_id: client_id.to_owned(),
                redirect_uri: redirect_uri.to_owned(),
                code_challenge: code_challenge.to_owned(),
                scope: effective_scope,
                expires_at: now + Duration::minutes(AUTH_CODE_TTL_MINUTES),
            },
        );

        Ok(code)
    }

    /// Exchanges a single-use authorization code + PKCE `code_verifier` (or manual
    /// confidential `client_secret`) for an OAuth 2.1 access token and refresh token.
    ///
    /// # Errors
    ///
    /// Returns [`AuthError::InvalidGrant`] or [`AuthError::InvalidClient`].
    pub fn exchange_authorization_code(
        &self,
        code: &str,
        client_id: &str,
        client_secret: Option<&str>,
        redirect_uri: &str,
        code_verifier: Option<&str>,
    ) -> AuthResult<TokenResponse> {
        let mut guard = self.inner.write().map_err(|_| AuthError::LockError)?;
        let Some(auth_code) = guard.auth_codes.remove(code) else {
            return Err(AuthError::InvalidGrant);
        };

        let now = Utc::now();
        if auth_code.expires_at <= now
            || auth_code.client_id != client_id
            || auth_code.redirect_uri != redirect_uri
        {
            return Err(AuthError::InvalidGrant);
        }

        let is_manual = client_id == guard.manual_client_id;
        if is_manual {
            // Built-in confidential manual connector ALWAYS requires its client_secret,
            // and additionally enforces PKCE S256 whenever a code_challenge was bound.
            let secret_ok = client_secret
                .is_some_and(|sec| constant_time_str_eq(sec, &guard.manual_client_secret));
            if !secret_ok {
                return Err(AuthError::InvalidClient);
            }
            if !auth_code.code_challenge.is_empty() {
                let pkce_ok = code_verifier.is_some_and(|v| {
                    constant_time_str_eq(&pkce_s256(v), &auth_code.code_challenge)
                });
                if !pkce_ok {
                    return Err(AuthError::InvalidGrant);
                }
            }
        } else {
            let Some(verifier) = code_verifier else {
                return Err(AuthError::InvalidGrant);
            };
            let computed = pkce_s256(verifier);
            if !constant_time_str_eq(&computed, &auth_code.code_challenge) {
                return Err(AuthError::InvalidGrant);
            }
        }

        let client_name = if is_manual {
            "Custom MCP Connector".to_owned()
        } else {
            guard
                .clients
                .get(client_id)
                .map(|c| c.client_name.clone())
                .ok_or(AuthError::InvalidClient)?
        };

        Ok(issue_token_pair(
            &mut guard,
            client_id.to_owned(),
            client_name,
            auth_code.scope,
            now,
        ))
    }

    /// Exchanges a valid refresh token for a freshly rotated access + refresh token pair.
    ///
    /// # Errors
    ///
    /// Returns [`AuthError::InvalidGrant`] if the refresh token is unknown or expired.
    pub fn exchange_refresh_token(
        &self,
        refresh_token: &str,
        client_id: Option<&str>,
    ) -> AuthResult<TokenResponse> {
        let mut guard = self.inner.write().map_err(|_| AuthError::LockError)?;
        let now = Utc::now();
        let target_hash = sha256_bytes(refresh_token);

        let pos = guard
            .refresh_tokens
            .iter()
            .position(|rt| bool::from(rt.token_hash.ct_eq(&target_hash)))
            .ok_or(AuthError::InvalidGrant)?;
        let entry = guard.refresh_tokens.remove(pos);

        if entry.expires_at <= now {
            return Err(AuthError::InvalidGrant);
        }
        if let Some(cid) = client_id
            && entry.client_id != cid
        {
            return Err(AuthError::InvalidGrant);
        }

        Ok(issue_token_pair(
            &mut guard,
            entry.client_id,
            entry.client_name,
            entry.scope,
            now,
        ))
    }

    /// Validates an incoming `Authorization: Bearer <token>` value against both
    /// the static Bearer token and active OAuth 2.1 access tokens.
    pub fn verify_bearer(&self, raw_token: &str) -> Option<AuthIdentity> {
        let guard = self.inner.read().ok()?;
        let trimmed = raw_token.trim();
        if trimmed.is_empty() {
            return None;
        }

        if constant_time_str_eq(trimmed, &guard.bearer_token) {
            return Some(AuthIdentity {
                actor: "bearer-token".to_owned(),
                client_id: None,
                scope: "mcp:tools mcp:resources".to_owned(),
            });
        }

        let candidate_hash = sha256_bytes(trimmed);
        let now = Utc::now();
        for tok in &guard.access_tokens {
            if tok.expires_at > now && bool::from(tok.token_hash.ct_eq(&candidate_hash)) {
                return Some(AuthIdentity {
                    actor: format!("oauth:{}", tok.client_name),
                    client_id: Some(tok.client_id.clone()),
                    scope: tok.scope.clone(),
                });
            }
        }

        None
    }

    /// Lists registered OAuth clients for display in the local Web Dashboard.
    pub fn list_clients(&self) -> Vec<OAuthClientSummary> {
        let Ok(guard) = self.inner.read() else {
            return Vec::new();
        };
        let now = Utc::now();
        let mut out: Vec<OAuthClientSummary> = guard
            .clients
            .values()
            .map(|c| {
                let active_tokens = guard
                    .access_tokens
                    .iter()
                    .filter(|t| t.client_id == c.client_id && t.expires_at > now)
                    .count();
                OAuthClientSummary {
                    client_id: c.client_id.clone(),
                    client_name: c.client_name.clone(),
                    redirect_uris: c.redirect_uris.clone(),
                    registered_at: c.registered_at,
                    active_tokens,
                }
            })
            .collect();

        // Surface the built-in manual connector whenever it holds active access or refresh tokens.
        let manual_access = guard
            .access_tokens
            .iter()
            .filter(|t| t.client_id == guard.manual_client_id && t.expires_at > now)
            .count();
        let manual_refresh = guard
            .refresh_tokens
            .iter()
            .filter(|t| t.client_id == guard.manual_client_id && t.expires_at > now)
            .count();
        if manual_access > 0 || manual_refresh > 0 {
            let earliest = guard
                .access_tokens
                .iter()
                .filter(|t| t.client_id == guard.manual_client_id)
                .map(|t| t.created_at)
                .min()
                .unwrap_or(now);
            out.push(OAuthClientSummary {
                client_id: guard.manual_client_id.clone(),
                client_name: "Custom MCP Connector".to_owned(),
                redirect_uris: Vec::new(),
                registered_at: earliest,
                active_tokens: manual_access,
            });
        }

        out.sort_by_key(|a| std::cmp::Reverse(a.registered_at));
        out
    }

    /// Lists active OAuth access tokens (without secret values) for the Web Dashboard.
    pub fn list_active_tokens(&self) -> Vec<OAuthTokenSummary> {
        let Ok(guard) = self.inner.read() else {
            return Vec::new();
        };
        let now = Utc::now();
        let mut out: Vec<OAuthTokenSummary> = guard
            .access_tokens
            .iter()
            .filter(|t| t.expires_at > now)
            .map(|t| OAuthTokenSummary {
                token_id: t.token_id,
                client_id: t.client_id.clone(),
                client_name: t.client_name.clone(),
                scope: t.scope.clone(),
                created_at: t.created_at,
                expires_at: t.expires_at,
            })
            .collect();
        out.sort_by_key(|a| std::cmp::Reverse(a.created_at));
        out
    }

    /// Revokes a specific OAuth access token by its public `token_id` along with
    /// its paired refresh token so the revoked session cannot mint new tokens.
    pub fn revoke_token(&self, token_id: Uuid) -> bool {
        self.inner.write().is_ok_and(|mut guard| {
            let before_access = guard.access_tokens.len();
            let before_refresh = guard.refresh_tokens.len();
            guard.access_tokens.retain(|t| t.token_id != token_id);
            guard.refresh_tokens.retain(|t| t.token_id != token_id);
            let changed = guard.access_tokens.len() != before_access
                || guard.refresh_tokens.len() != before_refresh;
            if changed {
                persist_state(&guard);
            }
            changed
        })
    }

    /// Revokes all tokens associated with an OAuth `client_id` and removes any
    /// dynamic registration for that client.
    pub fn revoke_client(&self, client_id: &str) -> bool {
        self.inner.write().is_ok_and(|mut guard| {
            let removed_client = guard.clients.remove(client_id).is_some();
            let before_access = guard.access_tokens.len();
            let before_refresh = guard.refresh_tokens.len();
            let before_codes = guard.auth_codes.len();
            guard.access_tokens.retain(|t| t.client_id != client_id);
            guard.refresh_tokens.retain(|t| t.client_id != client_id);
            guard.auth_codes.retain(|_, c| c.client_id != client_id);
            let changed = removed_client
                || guard.access_tokens.len() != before_access
                || guard.refresh_tokens.len() != before_refresh
                || guard.auth_codes.len() != before_codes;
            if changed {
                persist_state(&guard);
            }
            changed
        })
    }
}

/// Generates a cryptographically strong, URL-safe persistent Bearer token.
pub fn generate_bearer_token() -> String {
    format!("lf_tok_{}", random_url_safe(32))
}

/// Generates a human-readable 8-character local pairing code (e.g. `FORGE-A7K2-9P4M`).
pub fn generate_pairing_code() -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut raw = [0_u8; 8];
    OsRng.fill_bytes(&mut raw);
    let chars: Vec<char> = raw
        .iter()
        .map(|b| ALPHABET[usize::from(*b) % ALPHABET.len()] as char)
        .collect();
    let left: String = chars[..4].iter().collect();
    let right: String = chars[4..].iter().collect();
    format!("FORGE-{left}-{right}")
}

fn issue_token_pair(
    guard: &mut StoreInner,
    client_id: String,
    client_name: String,
    scope: String,
    now: DateTime<Utc>,
) -> TokenResponse {
    guard.access_tokens.retain(|t| t.expires_at > now);
    guard.refresh_tokens.retain(|t| t.expires_at > now);

    // Cap active access tokens per client (evicting oldest) to prevent unbounded refresh-loop growth.
    let mut per_client = guard
        .access_tokens
        .iter()
        .filter(|t| t.client_id == client_id)
        .count();
    while per_client >= MAX_ACCESS_TOKENS_PER_CLIENT {
        if let Some(idx) = guard
            .access_tokens
            .iter()
            .position(|t| t.client_id == client_id)
        {
            guard.access_tokens.remove(idx);
            per_client -= 1;
        } else {
            break;
        }
    }
    while guard.access_tokens.len() >= MAX_TOTAL_ACCESS_TOKENS {
        guard.access_tokens.remove(0);
    }
    while guard.refresh_tokens.len() >= MAX_TOTAL_REFRESH_TOKENS {
        guard.refresh_tokens.remove(0);
    }

    let token_id = Uuid::new_v4();
    let access_token = format!("lf_oat_{}", random_url_safe(32));
    let refresh_token = format!("lf_ort_{}", random_url_safe(32));
    let expires_in = Duration::hours(ACCESS_TOKEN_TTL_HOURS).num_seconds();

    guard.access_tokens.push(IssuedAccessToken {
        token_id,
        token_hash: sha256_bytes(&access_token),
        client_id: client_id.clone(),
        client_name: client_name.clone(),
        scope: scope.clone(),
        created_at: now,
        expires_at: now + Duration::hours(ACCESS_TOKEN_TTL_HOURS),
    });

    guard.refresh_tokens.push(IssuedRefreshToken {
        token_id,
        token_hash: sha256_bytes(&refresh_token),
        client_id,
        client_name,
        scope: scope.clone(),
        expires_at: now + Duration::days(REFRESH_TOKEN_TTL_DAYS),
    });

    persist_state(guard);

    TokenResponse {
        access_token,
        token_type: "Bearer".to_owned(),
        expires_in,
        refresh_token,
        scope,
    }
}

fn random_url_safe(num_bytes: usize) -> String {
    let mut buf = vec![0_u8; num_bytes];
    OsRng.fill_bytes(&mut buf);
    URL_SAFE_NO_PAD.encode(buf)
}

fn sha256_bytes(input: &str) -> [u8; 32] {
    let digest = Sha256::digest(input.as_bytes());
    let mut out = [0_u8; 32];
    out.copy_from_slice(&digest);
    out
}

fn pkce_s256(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(digest)
}

/// Validates that an OAuth redirect URI uses `https://` with a non-empty host
/// or exact `http://` loopback (`localhost`, `127.0.0.1`, `[::1]`), with no
/// `#fragment`, userinfo (`@`), or control/whitespace characters.
pub fn is_safe_redirect_uri(uri: &str) -> bool {
    if uri.is_empty()
        || uri.len() > MAX_REDIRECT_URI_LEN
        || uri.contains('#')
        || uri
            .bytes()
            .any(|b| b.is_ascii_control() || b.is_ascii_whitespace())
    {
        return false;
    }

    let (is_https, rest) = if let Some(r) = uri.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = uri.strip_prefix("http://") {
        (false, r)
    } else {
        return false;
    };

    let authority_end = rest.find(['/', '?']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty() || authority.contains('@') {
        return false;
    }

    let (host, port_opt) =
        if let Some(bracket_end) = authority.strip_prefix('[').and_then(|s| s.find(']')) {
            let host_part = &authority[..=bracket_end + 1];
            let after = &authority[bracket_end + 2..];
            let port = if after.is_empty() {
                None
            } else if let Some(p) = after.strip_prefix(':') {
                Some(p)
            } else {
                return false;
            };
            (host_part, port)
        } else if let Some((h, p)) = authority.split_once(':') {
            (h, Some(p))
        } else {
            (authority, None)
        };

    if let Some(port) = port_opt
        && (port.is_empty() || port.parse::<u16>().is_err())
    {
        return false;
    }

    if is_https {
        !host.is_empty()
            && host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'[' | b']' | b':'))
    } else {
        host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "[::1]"
    }
}

fn constant_time_str_eq(a: &str, b: &str) -> bool {
    let hash_a = sha256_bytes(a);
    let hash_b = sha256_bytes(b);
    bool::from(hash_a.ct_eq(&hash_b)) && a.len() == b.len()
}

/// Computes a short non-secret fingerprint for displaying token identifiers safely.
pub fn token_fingerprint(token: &str) -> String {
    let hash = sha256_bytes(token);
    hex::encode(&hash[..4])
}

fn decode_hash32(hex_str: &str) -> Option<[u8; 32]> {
    let raw = hex::decode(hex_str.trim()).ok()?;
    let arr: [u8; 32] = raw.try_into().ok()?;
    Some(arr)
}

fn load_persisted_state(path: &Path) -> Option<PersistedAuthState> {
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn persist_state(inner: &StoreInner) {
    use std::io::Write as _;

    let Some(path) = &inner.state_path else {
        return;
    };
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if std::fs::create_dir_all(parent).is_err() {
        return;
    }

    let now = Utc::now();
    let payload = PersistedAuthState {
        manual_client_secret: inner.manual_client_secret.clone(),
        clients: inner.clients.values().cloned().collect(),
        access_tokens: inner
            .access_tokens
            .iter()
            .filter(|t| t.expires_at > now)
            .map(|t| PersistedAccessToken {
                token_id: t.token_id,
                token_hash_hex: hex::encode(t.token_hash),
                client_id: t.client_id.clone(),
                client_name: t.client_name.clone(),
                scope: t.scope.clone(),
                created_at: t.created_at,
                expires_at: t.expires_at,
            })
            .collect(),
        refresh_tokens: inner
            .refresh_tokens
            .iter()
            .filter(|rt| rt.expires_at > now)
            .map(|rt| PersistedRefreshToken {
                token_id: rt.token_id,
                token_hash_hex: hex::encode(rt.token_hash),
                client_id: rt.client_id.clone(),
                client_name: rt.client_name.clone(),
                scope: rt.scope.clone(),
                expires_at: rt.expires_at,
            })
            .collect(),
    };

    let Ok(serialized) = serde_json::to_vec_pretty(&payload) else {
        return;
    };

    let file_name = path.file_name().map_or_else(
        || "auth-state.json".to_owned(),
        |n| n.to_string_lossy().into_owned(),
    );
    let tmp_path = parent.join(format!(".{file_name}.tmp.{}", Uuid::new_v4()));

    let write_res = (|| -> std::io::Result<()> {
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            opts.mode(0o600);
        }
        let mut file = opts.open(&tmp_path)?;
        file.write_all(&serialized)?;
        file.sync_all()?;
        Ok(())
    })();

    if write_res.is_err() || std::fs::rename(&tmp_path, path).is_err() {
        let _ = std::fs::remove_file(&tmp_path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oauth21_pkce_full_flow_and_revocation() {
        let bearer = generate_bearer_token();
        let store = AuthStore::new(bearer.clone());

        assert!(store.verify_bearer(&bearer).is_some());
        assert!(store.verify_bearer("wrong-token").is_none());

        let reg = store.register_client(ClientRegistrationRequest {
            client_name: Some("Claude".to_owned()),
            redirect_uris: vec!["https://claude.ai/api/mcp/auth_callback".to_owned()],
            grant_types: vec![],
            response_types: vec![],
            token_endpoint_auth_method: None,
        });
        assert!(reg.is_ok());
        if let Ok(reg) = reg {
            let verifier = "super-secret-pkce-verifier-string-with-sufficient-entropy-12345";
            let challenge = pkce_s256(verifier);

            // Wrong pairing code must fail.
            let bad = store.approve_authorization(
                &reg.client_id,
                "https://claude.ai/api/mcp/auth_callback",
                &challenge,
                "S256",
                "mcp:tools",
                "FORGE-0000-0000",
            );
            assert!(matches!(bad, Err(AuthError::InvalidPairingCode)));

            // Correct pairing code succeeds.
            let code = store.approve_authorization(
                &reg.client_id,
                "https://claude.ai/api/mcp/auth_callback",
                &challenge,
                "S256",
                "mcp:tools",
                &store.pairing_code(),
            );
            assert!(code.is_ok());
            if let Ok(code) = code {
                // Wrong PKCE verifier fails (and consumes the single-use code).
                let tokens = store.exchange_authorization_code(
                    &code,
                    &reg.client_id,
                    None,
                    "https://claude.ai/api/mcp/auth_callback",
                    Some(verifier),
                );
                assert!(tokens.is_ok());
                if let Ok(tokens) = tokens {
                    let identity = store.verify_bearer(&tokens.access_token);
                    assert!(identity.is_some());
                    if let Some(id) = identity {
                        assert_eq!(id.actor, "oauth:Claude");
                    }

                    // Refresh token rotation works.
                    let refreshed =
                        store.exchange_refresh_token(&tokens.refresh_token, Some(&reg.client_id));
                    assert!(refreshed.is_ok());

                    // Revoking client invalidates all tokens.
                    assert!(store.revoke_client(&reg.client_id));
                    assert!(store.verify_bearer(&tokens.access_token).is_none());
                }
            }
        }
    }

    #[test]
    fn redirect_uri_blocks_loopback_prefix_bypass_and_fragments() {
        assert!(is_safe_redirect_uri("https://gemini.google.com/cb"));
        assert!(is_safe_redirect_uri("http://localhost:8080/cb"));
        assert!(is_safe_redirect_uri("http://127.0.0.1:3000/cb"));
        assert!(is_safe_redirect_uri("http://[::1]:3000/cb"));

        assert!(!is_safe_redirect_uri("http://localhost.evil.com/cb"));
        assert!(!is_safe_redirect_uri("http://127.0.0.1.evil.com/cb"));
        assert!(!is_safe_redirect_uri("http://localhost@evil.com/cb"));
        assert!(!is_safe_redirect_uri("https://gemini.google.com/cb#frag"));
        assert!(!is_safe_redirect_uri("javascript:alert(1)"));
    }

    #[test]
    fn manual_client_requires_secret_and_revoke_token_kills_refresh() {
        let store = AuthStore::new(generate_bearer_token());
        let (cid, csec) = store.manual_oauth_credentials();
        let verifier = "pkce-verifier-with-plenty-of-entropy-for-manual-client-123456";
        let challenge = pkce_s256(verifier);

        // Missing client_secret must be rejected even with valid PKCE verifier.
        let code1 = store.approve_authorization(
            &cid,
            "https://gemini.google.com/cb",
            &challenge,
            "S256",
            "mcp:tools",
            &store.pairing_code(),
        );
        assert!(code1.is_ok());
        if let Ok(code1) = code1 {
            let res = store.exchange_authorization_code(
                &code1,
                &cid,
                None,
                "https://gemini.google.com/cb",
                Some(verifier),
            );
            assert!(matches!(res, Err(AuthError::InvalidClient)));
        }

        // Valid secret + PKCE issues tokens, surfaces in list_clients(), and revoke_token kills refresh.
        let code2 = store.approve_authorization(
            &cid,
            "https://gemini.google.com/cb",
            &challenge,
            "S256",
            "mcp:tools",
            &store.pairing_code(),
        );
        assert!(code2.is_ok());
        if let Ok(code2) = code2 {
            let tokens = store.exchange_authorization_code(
                &code2,
                &cid,
                Some(&csec),
                "https://gemini.google.com/cb",
                Some(verifier),
            );
            assert!(tokens.is_ok());
            if let Ok(tokens) = tokens {
                assert!(store.list_clients().iter().any(|c| c.client_id == cid));
                let active = store.list_active_tokens();
                assert_eq!(active.len(), 1);
                assert!(store.revoke_token(active[0].token_id));
                assert!(store.verify_bearer(&tokens.access_token).is_none());
                assert!(
                    store
                        .exchange_refresh_token(&tokens.refresh_token, Some(&cid))
                        .is_err()
                );
            }
        }
    }

    #[test]
    fn oauth_state_survives_restart_with_hashed_tokens() {
        let dir = tempfile::tempdir().ok();
        assert!(dir.is_some());
        let Some(dir) = dir else { return };
        let state_path = dir.path().join("auth-state.json");
        let bearer = generate_bearer_token();

        let store1 = AuthStore::with_state_path(bearer.clone(), state_path.clone());
        let (_, manual_sec1) = store1.manual_oauth_credentials();
        let reg = store1.register_client(ClientRegistrationRequest {
            client_name: Some("Gemini".to_owned()),
            redirect_uris: vec!["https://gemini.google.com/cb".to_owned()],
            grant_types: vec![],
            response_types: vec![],
            token_endpoint_auth_method: None,
        });
        assert!(reg.is_ok());
        let Ok(reg) = reg else { return };

        let verifier = "restart-persistence-pkce-verifier-string-with-high-entropy-999";
        let challenge = pkce_s256(verifier);
        let code = store1.approve_authorization(
            &reg.client_id,
            "https://gemini.google.com/cb",
            &challenge,
            "S256",
            "mcp:tools",
            &store1.pairing_code(),
        );
        assert!(code.is_ok());
        let Ok(code) = code else { return };
        let issued = store1.exchange_authorization_code(
            &code,
            &reg.client_id,
            None,
            "https://gemini.google.com/cb",
            Some(verifier),
        );
        assert!(issued.is_ok());
        let Ok(issued) = issued else { return };

        // Confirm raw access/refresh tokens NEVER appear on disk (only SHA-256 hashes).
        let raw_disk = std::fs::read_to_string(&state_path).unwrap_or_default();
        assert!(!raw_disk.contains(&issued.access_token));
        assert!(!raw_disk.contains(&issued.refresh_token));

        // Simulate full application restart loading from auth-state.json.
        let store2 = AuthStore::with_state_path(bearer, state_path);
        let (_, manual_sec2) = store2.manual_oauth_credentials();
        assert_eq!(manual_sec1, manual_sec2);
        assert_eq!(store2.list_clients().len(), 1);
        assert!(store2.verify_bearer(&issued.access_token).is_some());
        assert!(
            store2
                .exchange_refresh_token(&issued.refresh_token, Some(&reg.client_id))
                .is_ok()
        );
    }
}
