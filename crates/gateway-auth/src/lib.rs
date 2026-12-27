//! Authentication primitives for the admin and data planes.
//!
//! Milestone M1 uses static bearer tokens configured through environment
//! variables. Virtual keys (argon2 hashes, budgets, expiry) land in M3 and will
//! replace the data-plane policy behind the same interface.

#![warn(missing_docs)]

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use http::HeaderMap;
use http::header::AUTHORIZATION;
use rand::RngCore;
use rand::rngs::OsRng;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

/// Prefix used for API keys generated for directory resources.
pub const GENERATED_KEY_PREFIX: &str = "gw_";

/// Generate an independently random gateway API key.
///
/// The key is shown to the operator exactly once; only its hash is persisted.
pub fn generate_gateway_key() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    format!("{GENERATED_KEY_PREFIX}{}", URL_SAFE_NO_PAD.encode(bytes))
}

/// Hash a gateway API key for at-rest storage and cache lookup.
///
/// Generated keys carry 256 bits of cryptographic entropy, so a plain SHA-256
/// digest is sufficient and avoids adding slow password hashing to the data
/// plane hot path.
pub fn hash_gateway_key(token: &str) -> String {
    let digest = Sha256::digest(token.as_bytes());
    URL_SAFE_NO_PAD.encode(digest)
}

/// A set of accepted bearer tokens. An empty set disables authentication.
#[derive(Debug, Clone, Default)]
pub struct AuthPolicy {
    expected: Vec<String>,
}

impl AuthPolicy {
    /// Build a policy that accepts any of the supplied tokens.
    ///
    /// Empty tokens are ignored so an unset environment variable means
    /// "authentication disabled" rather than "accept an empty bearer token".
    pub fn from_tokens<I, S>(tokens: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let expected = tokens
            .into_iter()
            .map(Into::into)
            .filter(|token| !token.is_empty())
            .collect();
        Self { expected }
    }

    /// Build a policy from an optional single token.
    pub fn from_optional(token: Option<String>) -> Self {
        Self::from_tokens(token)
    }

    /// Whether this policy actually requires a token.
    pub fn is_enabled(&self) -> bool {
        !self.expected.is_empty()
    }

    /// Check an `Authorization` header against the policy.
    ///
    /// Returns `true` when authentication is disabled or the bearer token
    /// matches an expected token in constant time.
    pub fn is_authorized(&self, headers: &HeaderMap) -> bool {
        if !self.is_enabled() {
            return true;
        }
        let Some(token) = bearer_token(headers) else {
            return false;
        };
        self.expected
            .iter()
            .any(|expected| constant_time_eq(token, expected))
    }
}

/// Extract a bearer token from the `Authorization` header.
pub fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let token = token.trim();
    if token.is_empty() { None } else { Some(token) }
}

fn constant_time_eq(left: &str, right: &str) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.as_bytes().ct_eq(right.as_bytes()).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use http::HeaderValue;

    fn headers_with(value: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(AUTHORIZATION, HeaderValue::from_str(value).unwrap());
        headers
    }

    #[test]
    fn empty_policy_allows_anonymous_requests() {
        let policy = AuthPolicy::default();
        assert!(!policy.is_enabled());
        assert!(policy.is_authorized(&HeaderMap::new()));
    }

    #[test]
    fn requires_matching_bearer_token() {
        let policy = AuthPolicy::from_tokens(["admin-token-1", "admin-token-2"]);
        assert!(policy.is_enabled());
        assert!(!policy.is_authorized(&HeaderMap::new()));
        assert!(!policy.is_authorized(&headers_with("Basic abc")));
        assert!(!policy.is_authorized(&headers_with("Bearer wrong")));
        assert!(!policy.is_authorized(&headers_with("Bearer ")));
        assert!(policy.is_authorized(&headers_with("Bearer admin-token-1")));
        assert!(policy.is_authorized(&headers_with("bearer admin-token-2")));
    }

    #[test]
    fn empty_tokens_are_ignored() {
        let policy = AuthPolicy::from_tokens(["", ""]);
        assert!(!policy.is_enabled());
        assert!(policy.is_authorized(&HeaderMap::new()));
    }

    #[test]
    fn generated_gateway_keys_are_unique_and_hash_deterministically() {
        let first = generate_gateway_key();
        let second = generate_gateway_key();
        assert!(first.starts_with(GENERATED_KEY_PREFIX));
        assert_ne!(first, second);
        assert_eq!(hash_gateway_key(&first), hash_gateway_key(&first));
        assert_ne!(hash_gateway_key(&first), hash_gateway_key(&second));
        assert!(!hash_gateway_key(&first).contains(&first));
    }
}
