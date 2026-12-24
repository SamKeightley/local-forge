//! Authentication and authorization engine for `LocalForge`.
//!
//! Provides two complementary authentication flows for remote cloud MCP clients:
//!
//! 1. **OAuth 2.1 with PKCE (`S256`) and Dynamic Client Registration (RFC 7591)**,
//!    advertising RFC 9728 Protected Resource Metadata and RFC 8414 Authorization
//!    Server Metadata so cloud platforms such as Claude and `ChatGPT` can connect
//!    automatically. Browser consent requires the user's local pairing code.
//! 2. **Constant-time Bearer token authentication**, suitable for CLI tools,
//!    scripts, and custom MCP clients that accept a static `Authorization: Bearer` header.

#![forbid(unsafe_code)]

pub mod error;
pub mod store;

pub use error::{AuthError, AuthResult};
pub use store::{
    AuthIdentity, AuthStore, AuthorizationServerMetadata, ClientRegistrationRequest,
    ClientRegistrationResponse, OAuthClientSummary, OAuthTokenSummary, ProtectedResourceMetadata,
    TokenResponse, generate_bearer_token, generate_pairing_code,
};
