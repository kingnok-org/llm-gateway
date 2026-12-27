//! Secret string wrapper.
//!
//! Intentionally kept in a private module of `gateway-core` and re-exported
//! from `crypto` so every `Debug`/log formatting path redacts the value.

use std::fmt;

use serde::{Deserialize, Serialize};

/// A string whose `Debug` representation is always redacted.
///
/// The plaintext is available only through [`SecretString::expose`]. Use it
/// solely when injecting credentials into upstream requests.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SecretString(String);

impl SecretString {
    /// Wrap a plaintext secret.
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// Borrow the plaintext secret.
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// Returns `true` when the secret is empty.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Debug for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretString(***)")
    }
}

impl From<String> for SecretString {
    fn from(value: String) -> Self {
        Self(value)
    }
}

impl From<&str> for SecretString {
    fn from(value: &str) -> Self {
        Self(value.to_owned())
    }
}
