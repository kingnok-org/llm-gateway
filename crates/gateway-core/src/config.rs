//! Runtime settings shared by the proxy and server crates.

use crate::crypto::SecretString;

/// Default maximum accepted request body size (10 MiB).
pub const DEFAULT_MAX_BODY_BYTES: usize = 10 * 1024 * 1024;

/// Default A2A agent heartbeat expiry window in seconds.
pub const DEFAULT_A2A_MAX_AGE_SECS: u64 = 45;

/// Default interval for pruning inactive A2A agents in seconds.
pub const DEFAULT_A2A_PRUNE_INTERVAL_SECS: u64 = 15;

/// Gateway settings assembled from environment variables at startup.
#[derive(Debug, Clone)]
pub struct Settings {
    /// Bind address.
    pub host: String,
    /// Bind port.
    pub port: u16,
    /// SQLx connection string: `sqlite://`, `mysql://` (`mariadb://`) or
    /// `postgres://` (`postgresql://`).
    pub database_url: String,
    /// Base64 encoded 32-byte key used for upstream API key encryption.
    pub master_key: SecretString,
    /// Optional admin API bearer token. `None` leaves the admin API open
    /// (intended for local development only).
    pub admin_token: Option<SecretString>,
    /// Allow loopback/private upstream base URLs for testing and lab setups.
    pub allow_private_upstreams: bool,
    /// Browser origins allowed to call the API. Empty disables CORS headers.
    pub cors_origins: Vec<String>,
    /// Maximum request body size accepted by Axum.
    pub max_body_bytes: usize,
    /// Maximum age in seconds since an A2A agent's last registration/heartbeat.
    pub a2a_max_age_secs: u64,
    /// Interval in seconds between background A2A registry prune runs.
    pub a2a_prune_interval_secs: u64,
}

impl Settings {
    /// Returns `true` when admin endpoints require a bearer token.
    pub fn admin_auth_enabled(&self) -> bool {
        self.admin_token
            .as_ref()
            .map(|token| !token.is_empty())
            .unwrap_or(false)
    }
}
