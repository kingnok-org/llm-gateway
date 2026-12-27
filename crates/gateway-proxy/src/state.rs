//! Shared application state and provider cache.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use gateway_a2a::A2aClient;
use gateway_auth::AuthPolicy;
use gateway_core::a2a::AgentCard;
use gateway_core::config::Settings;
use gateway_core::crypto::SecretCipher;
use gateway_core::error::AppError;
use gateway_core::model::{McpServerConfig, ProviderConfig};
use gateway_mcp::McpClient;
use gateway_providers::Provider;
use gateway_providers::registry::ProviderRegistry;
use gateway_storage::{DatabaseStore, StorageError, decrypt_mcp_record, decrypt_record};
use tokio::sync::RwLock;

/// Data-plane access scope resolved by the gateway auth middleware.
#[derive(Debug, Clone, Default)]
pub struct GatewayAccess {
    provider_ids: Vec<String>,
}

impl GatewayAccess {
    /// Create an access scope for a generated directory API key.
    pub fn scoped(provider_ids: Vec<String>) -> Self {
        Self { provider_ids }
    }

    /// Whether this caller may use the provider with the given id.
    pub fn allows_provider(&self, provider_id: &str) -> bool {
        self.provider_ids.iter().any(|id| id == provider_id)
    }
}

/// Runtime snapshot of an A2A agent registered with the discovery registry.
#[derive(Debug, Clone)]
pub struct A2aAgentEntry {
    /// Latest agent card submitted through `/registry/register`.
    pub card: AgentCard,
    /// Timestamp of the first successful registration for this URL.
    pub registered_at: DateTime<Utc>,
    /// Timestamp of the most recent registration or heartbeat.
    pub last_seen: DateTime<Utc>,
}

/// Shared state for every Axum handler.
pub struct AppState {
    /// Persistent configuration store.
    pub store: DatabaseStore,
    /// Provider adapter registry (wire protocol dispatch).
    pub registry: ProviderRegistry,
    /// Cipher used to encrypt/decrypt upstream API keys.
    pub cipher: SecretCipher,
    /// Runtime settings.
    pub settings: Settings,
    /// Authentication policy for `/api/v1/*`.
    pub admin_auth: AuthPolicy,
    /// Decrypted provider configurations, newest first. Read on the hot path
    /// instead of querying the database for every completion request.
    providers: RwLock<Vec<ProviderConfig>>,
    /// Dynamic directory API key hash -> associated provider ids.
    gateway_keys: RwLock<HashMap<String, Vec<String>>>,
    /// Decrypted MCP server registrations, newest first.
    mcp_servers: RwLock<Vec<McpServerConfig>>,
    /// Ephemeral A2A agent registrations keyed by agent endpoint URL.
    a2a_agents: RwLock<HashMap<String, A2aAgentEntry>>,
    /// Shared HTTP client for upstream MCP servers.
    pub mcp_client: McpClient,
    /// Shared HTTP client for test-invoking registered A2A agents.
    pub a2a_client: A2aClient,
}

impl std::fmt::Debug for AppState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppState")
            .field("registry", &self.registry)
            .field("settings", &self.settings)
            .field("admin_auth", &self.admin_auth)
            .finish_non_exhaustive()
    }
}

impl AppState {
    /// Assemble state, decrypting and caching all persisted providers.
    pub async fn new(settings: Settings, store: DatabaseStore) -> Result<Arc<Self>, AppError> {
        let registry = ProviderRegistry::new().map_err(|error| {
            AppError::Internal(format!("failed to build provider registry: {error}"))
        })?;
        let cipher = SecretCipher::from_base64(settings.master_key.expose())
            .map_err(|error| AppError::Internal(format!("invalid GATEWAY_MASTER_KEY: {error}")))?;
        let mcp_client = McpClient::new().map_err(|error| {
            AppError::Internal(format!("failed to build MCP HTTP client: {error}"))
        })?;
        let a2a_client = A2aClient::new().map_err(|error| {
            AppError::Internal(format!("failed to build A2A HTTP client: {error}"))
        })?;
        let admin_auth = AuthPolicy::from_optional(
            settings
                .admin_token
                .as_ref()
                .filter(|token| !token.is_empty())
                .map(|token| token.expose().to_owned()),
        );
        let state = Arc::new(Self {
            store,
            registry,
            cipher,
            settings,
            admin_auth,
            providers: RwLock::new(Vec::new()),
            gateway_keys: RwLock::new(HashMap::new()),
            mcp_servers: RwLock::new(Vec::new()),
            a2a_agents: RwLock::new(HashMap::new()),
            mcp_client,
            a2a_client,
        });
        state.reload_providers().await?;
        state.reload_gateway_keys().await?;
        state.reload_mcp_servers().await?;
        state.start_a2a_prune_task();
        Ok(state)
    }

    /// Register or renew an A2A agent card. Re-registering the same URL
    /// replaces the stored card and refreshes `last_seen` while preserving the
    /// original registration timestamp.
    pub async fn register_a2a_agent(&self, card: AgentCard) -> A2aAgentEntry {
        let now = Utc::now();
        let key = card.url.clone();
        let mut agents = self.a2a_agents.write().await;
        let registered_at = agents
            .get(&key)
            .map(|entry| entry.registered_at)
            .unwrap_or(now);
        let entry = A2aAgentEntry {
            card,
            registered_at,
            last_seen: now,
        };
        agents.insert(key, entry.clone());
        entry
    }

    /// Refresh `last_seen` for a registered agent. Returns `false` when the
    /// URL is unknown.
    pub async fn heartbeat_a2a_agent(&self, url: &str) -> bool {
        let mut agents = self.a2a_agents.write().await;
        match agents.get_mut(url) {
            Some(entry) => {
                entry.last_seen = Utc::now();
                true
            }
            None => false,
        }
    }

    /// Remove an A2A agent registration. Returns `false` when it did not exist.
    pub async fn unregister_a2a_agent(&self, url: &str) -> bool {
        self.a2a_agents.write().await.remove(url).is_some()
    }

    /// Snapshot of registered A2A agents ordered by most recent heartbeat.
    pub async fn list_a2a_agents(&self) -> Vec<A2aAgentEntry> {
        let mut entries: Vec<A2aAgentEntry> =
            self.a2a_agents.read().await.values().cloned().collect();
        entries.sort_by(|left, right| {
            right
                .last_seen
                .cmp(&left.last_seen)
                .then_with(|| left.card.url.cmp(&right.card.url))
        });
        entries
    }

    /// Look up one registered A2A agent by its endpoint URL.
    pub async fn find_a2a_agent(&self, url: &str) -> Option<A2aAgentEntry> {
        self.a2a_agents.read().await.get(url).cloned()
    }

    /// Remove agents whose last registration/heartbeat is older than the
    /// configured TTL. Returns the number of pruned entries.
    pub async fn prune_inactive_a2a_agents(&self) -> usize {
        self.prune_inactive_a2a_agents_at(Utc::now()).await
    }

    /// Remove agents that would be expired at `now`. Split out from
    /// [`Self::prune_inactive_a2a_agents`] so maintenance can be tested without
    /// waiting for the real TTL.
    pub async fn prune_inactive_a2a_agents_at(&self, now: DateTime<Utc>) -> usize {
        let max_age_ms =
            i64::try_from(self.settings.a2a_max_age_secs.saturating_mul(1_000)).unwrap_or(i64::MAX);
        let mut agents = self.a2a_agents.write().await;
        let before = agents.len();
        agents.retain(|_, entry| {
            now.signed_duration_since(entry.last_seen)
                .num_milliseconds()
                <= max_age_ms
        });
        before - agents.len()
    }

    fn start_a2a_prune_task(self: &Arc<Self>) {
        let weak = Arc::downgrade(self);
        let interval_secs = self.settings.a2a_prune_interval_secs.max(1);
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(interval_secs));
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            ticker.tick().await;
            loop {
                ticker.tick().await;
                let Some(state) = weak.upgrade() else {
                    break;
                };
                let pruned = state.prune_inactive_a2a_agents().await;
                if pruned > 0 {
                    tracing::info!(pruned, "pruned inactive A2A agents");
                }
            }
        });
    }

    /// Reload decrypted MCP server registrations from storage.
    pub async fn reload_mcp_servers(&self) -> Result<(), AppError> {
        let records = self
            .store
            .list_mcp_servers()
            .await
            .map_err(map_storage_error)?;
        let mut configs = Vec::with_capacity(records.len());
        for record in records {
            let server_id = record.id.clone();
            let config = decrypt_mcp_record(record, |ciphertext| {
                self.cipher
                    .decrypt(ciphertext)
                    .map(|secret| secret.expose().to_owned())
                    .map_err(|error| error.to_string())
            })
            .map_err(|error| {
                AppError::Internal(format!(
                    "failed to decrypt stored credentials for MCP server {server_id}: {error}"
                ))
            })?;
            configs.push(config);
        }
        *self.mcp_servers.write().await = configs;
        Ok(())
    }

    /// Snapshot of cached MCP servers, newest first.
    pub async fn list_mcp_server_configs(&self) -> Vec<McpServerConfig> {
        self.mcp_servers.read().await.clone()
    }

    /// Look up a cached MCP server by id.
    pub async fn find_mcp_server(&self, id: &str) -> Option<McpServerConfig> {
        self.mcp_servers
            .read()
            .await
            .iter()
            .find(|server| server.id == id)
            .cloned()
    }

    /// Reload dynamic directory API keys from storage.
    pub async fn reload_gateway_keys(&self) -> Result<(), AppError> {
        let records = self
            .store
            .list_gateway_keys()
            .await
            .map_err(map_storage_error)?;
        let mut keys = HashMap::with_capacity(records.len());
        for record in records {
            keys.insert(record.key_hash, record.provider_ids);
        }
        *self.gateway_keys.write().await = keys;
        Ok(())
    }

    /// Resolve a generated directory API key hash to its provider scope.
    pub async fn lookup_gateway_key(&self, key_hash: &str) -> Option<Vec<String>> {
        self.gateway_keys.read().await.get(key_hash).cloned()
    }

    /// Reload the decrypted provider cache from storage.
    pub async fn reload_providers(&self) -> Result<(), AppError> {
        let records = self
            .store
            .list_providers()
            .await
            .map_err(map_storage_error)?;
        let mut configs = Vec::with_capacity(records.len());
        for record in records {
            let provider_id = record.id.clone();
            let config = decrypt_record(record, |ciphertext| {
                self.cipher
                    .decrypt(ciphertext)
                    .map(|secret| secret.expose().to_owned())
                    .map_err(|error| error.to_string())
            })
            .map_err(|error| {
                AppError::Internal(format!(
                    "failed to decrypt stored credentials for provider {provider_id}: {error}"
                ))
            })?;
            configs.push(config);
        }
        *self.providers.write().await = configs;
        Ok(())
    }

    /// Snapshot of cached providers, newest first.
    pub async fn list_provider_configs(&self) -> Vec<ProviderConfig> {
        self.providers.read().await.clone()
    }

    /// Look up a cached provider by id.
    pub async fn find_provider(&self, id: &str) -> Option<ProviderConfig> {
        self.providers
            .read()
            .await
            .iter()
            .find(|provider| provider.id == id)
            .cloned()
    }

    /// Find the first enabled provider that advertises `model`, is allowed by
    /// the caller's access scope, and return its wire-protocol adapter. This is
    /// the only routing decision in the proxy.
    pub async fn resolve_route(
        &self,
        model: &str,
        access: &GatewayAccess,
    ) -> Result<(ProviderConfig, Arc<dyn Provider>), AppError> {
        let providers = self.providers.read().await;
        let provider = providers
            .iter()
            .find(|provider| {
                provider.enabled
                    && access.allows_provider(&provider.id)
                    && provider.models.iter().any(|name| name == model)
            })
            .cloned()
            .ok_or_else(|| AppError::ModelNotFound(model.to_owned()))?;
        drop(providers);
        let adapter = self
            .registry
            .for_kind(provider.kind)
            .map_err(AppError::from)?;
        Ok((provider, adapter))
    }
}

/// Translate storage failures into `AppError`, logging details server-side.
pub fn map_storage_error(error: StorageError) -> AppError {
    match error {
        StorageError::NameConflict => {
            AppError::Conflict("供应商名称已存在（不区分大小写）".to_owned())
        }
        StorageError::Conflict(field) => AppError::Conflict(match field {
            "email" => "邮箱已存在（不区分大小写）".to_owned(),
            "code" => "组织编码已存在（不区分大小写）".to_owned(),
            "name" => "名称已存在（不区分大小写）".to_owned(),
            _ => "记录已存在（唯一字段冲突）".to_owned(),
        }),
        StorageError::InvalidReference => {
            AppError::Validation("关联的组织、人员或供应商不存在".to_owned())
        }
        other => AppError::Internal(other.to_string()),
    }
}
