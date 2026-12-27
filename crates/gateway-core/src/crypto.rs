//! Static encryption for upstream API keys (AES-256-GCM) and helpers for
//! masking secrets in API responses.

use aes_gcm::aead::{Aead, AeadCore, KeyInit, OsRng};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use thiserror::Error;

pub use crate::secret::SecretString;
use crate::secret::SecretString as Secret;

/// Required AES-256 key length in bytes.
pub const MASTER_KEY_LEN: usize = 32;

const NONCE_LEN: usize = 12;
const CIPHERTEXT_PREFIX: &str = "v1.";

/// Errors produced while parsing keys or encrypting/decrypting secrets.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum CryptoError {
    /// The master key was not valid base64.
    #[error("master key is not valid base64")]
    InvalidBase64,
    /// The decoded master key is not exactly 32 bytes.
    #[error("master key must decode to exactly 32 bytes")]
    InvalidKeyLength,
    /// Ciphertext is malformed or uses an unknown version.
    #[error("ciphertext is malformed")]
    InvalidCiphertext,
    /// Encryption failed.
    #[error("failed to encrypt secret")]
    Encrypt,
    /// Decryption or authentication failed.
    #[error("failed to decrypt secret (wrong master key or corrupted data)")]
    Decrypt,
    /// Decrypted bytes were not valid UTF-8.
    #[error("decrypted secret is not valid UTF-8")]
    InvalidUtf8,
}

/// AES-256-GCM cipher bound to a 32-byte master key.
#[derive(Clone)]
pub struct SecretCipher {
    key: [u8; MASTER_KEY_LEN],
}

impl std::fmt::Debug for SecretCipher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SecretCipher(***)")
    }
}

impl SecretCipher {
    /// Build a cipher from a standard base64 encoded 32-byte key.
    pub fn from_base64(encoded: &str) -> Result<Self, CryptoError> {
        let decoded = STANDARD
            .decode(encoded.trim())
            .map_err(|_| CryptoError::InvalidBase64)?;
        Self::from_bytes(&decoded)
    }

    /// Build a cipher from raw key bytes.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, CryptoError> {
        let key: [u8; MASTER_KEY_LEN] = bytes
            .try_into()
            .map_err(|_| CryptoError::InvalidKeyLength)?;
        Ok(Self { key })
    }

    fn cipher(&self) -> Aes256Gcm {
        Aes256Gcm::new_from_slice(&self.key).expect("key length is validated at construction")
    }

    /// Encrypt a plaintext secret. Output format: `v1.<base64url(nonce||ciphertext)>`.
    pub fn encrypt(&self, plaintext: &str) -> Result<String, CryptoError> {
        let nonce = Aes256Gcm::generate_nonce(&mut OsRng);
        let ciphertext = self
            .cipher()
            .encrypt(&nonce, plaintext.as_bytes())
            .map_err(|_| CryptoError::Encrypt)?;
        let mut payload = Vec::with_capacity(NONCE_LEN + ciphertext.len());
        payload.extend_from_slice(&nonce);
        payload.extend_from_slice(&ciphertext);
        Ok(format!(
            "{CIPHERTEXT_PREFIX}{}",
            URL_SAFE_NO_PAD.encode(payload)
        ))
    }

    /// Decrypt a value produced by [`SecretCipher::encrypt`].
    pub fn decrypt(&self, token: &str) -> Result<Secret, CryptoError> {
        let encoded = token
            .strip_prefix(CIPHERTEXT_PREFIX)
            .ok_or(CryptoError::InvalidCiphertext)?;
        let payload = URL_SAFE_NO_PAD
            .decode(encoded)
            .map_err(|_| CryptoError::InvalidCiphertext)?;
        if payload.len() <= NONCE_LEN {
            return Err(CryptoError::InvalidCiphertext);
        }
        let (nonce, ciphertext) = payload.split_at(NONCE_LEN);
        let plaintext = self
            .cipher()
            .decrypt(Nonce::from_slice(nonce), ciphertext)
            .map_err(|_| CryptoError::Decrypt)?;
        let value = String::from_utf8(plaintext).map_err(|_| CryptoError::InvalidUtf8)?;
        Ok(SecretString::new(value))
    }
}

/// Mask a configured secret for display. Returns `None` when nothing is set.
///
/// Only the last four characters are shown, and only when the secret is long
/// enough. The full plaintext is never sent back by the admin API.
pub fn mask_secret(secret: &str) -> Option<String> {
    if secret.is_empty() {
        return None;
    }
    let chars: Vec<char> = secret.chars().collect();
    if chars.len() >= 8 {
        let tail: String = chars[chars.len() - 4..].iter().collect();
        Some(format!("••••••••{tail}"))
    } else {
        Some("••••••••".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cipher() -> SecretCipher {
        SecretCipher::from_bytes(&[7u8; MASTER_KEY_LEN]).unwrap()
    }

    #[test]
    fn encrypt_then_decrypt_round_trips() {
        let cipher = cipher();
        let token = cipher.encrypt("test-upstream-secret").unwrap();
        assert!(token.starts_with("v1."));
        assert_ne!(token, "test-upstream-secret");
        assert_eq!(
            cipher.decrypt(&token).unwrap().expose(),
            "test-upstream-secret"
        );
    }

    #[test]
    fn same_plaintext_produces_different_ciphertexts() {
        let cipher = cipher();
        let first = cipher.encrypt("same-secret").unwrap();
        let second = cipher.encrypt("same-secret").unwrap();
        assert_ne!(first, second, "nonce must be random for every encryption");
    }

    #[test]
    fn decrypt_with_wrong_key_fails() {
        let token = cipher().encrypt("secret").unwrap();
        let other = SecretCipher::from_bytes(&[9u8; MASTER_KEY_LEN]).unwrap();
        assert_eq!(other.decrypt(&token), Err(CryptoError::Decrypt));
    }

    #[test]
    fn tampered_ciphertext_fails() {
        let cipher = cipher();
        let token = cipher.encrypt("secret").unwrap();
        let mut chars: Vec<char> = token.chars().collect();
        let last = chars.len() - 2;
        chars[last] = if chars[last] == 'A' { 'B' } else { 'A' };
        let tampered: String = chars.into_iter().collect();
        assert!(cipher.decrypt(&tampered).is_err());
    }

    #[test]
    fn invalid_master_keys_are_rejected() {
        assert_eq!(
            SecretCipher::from_base64("not base64 !!!").unwrap_err(),
            CryptoError::InvalidBase64
        );
        let short = STANDARD.encode([1u8; 16]);
        assert_eq!(
            SecretCipher::from_base64(&short).unwrap_err(),
            CryptoError::InvalidKeyLength
        );
    }

    #[test]
    fn debug_output_redacts_secrets() {
        let secret = SecretString::new("top-secret-value");
        assert!(!format!("{secret:?}").contains("top-secret-value"));
        assert!(!format!("{:?}", cipher()).contains("7, 7"));
    }

    #[test]
    fn masking_only_reveals_last_four_characters() {
        assert_eq!(mask_secret(""), None);
        assert_eq!(mask_secret("short").as_deref(), Some("••••••••"));
        assert_eq!(
            mask_secret("test-upstream-secret-9876").as_deref(),
            Some("••••••••9876")
        );
    }
}
