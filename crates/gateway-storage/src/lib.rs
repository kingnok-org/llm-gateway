//! Configurable SQL repository for gateway configuration.
//!
//! The backend is selected from the `DATABASE_URL` scheme and supports SQLite,
//! MySQL/MariaDB (MySQL protocol) and PostgreSQL through SQLx's runtime-generic
//! driver. Queries use explicit column lists and runtime-checked `sqlx::query`
//! calls so the crate builds without a live database.

#![warn(missing_docs)]

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::Path;
use std::str::FromStr;
use std::time::Duration;

use chrono::{DateTime, SecondsFormat, Utc};
use gateway_core::model::{McpTool, ProviderConfig, ProviderKind};
use sqlx::any::{AnyConnectOptions, AnyPoolOptions, AnyRow, AnyTypeInfoKind};
use sqlx::{Any, Pool, Row, ValueRef};
use thiserror::Error;

/// Storage errors.
#[derive(Debug, Error)]
pub enum StorageError {
    /// The database returned an error.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    /// Running embedded migrations failed.
    #[error("migration failed: {0}")]
    Migration(String),
    /// A provider with the same name already exists.
    #[error("provider name already exists")]
    NameConflict,
    /// A unique field already exists. The value names the conflicting field
    /// (`name`, `code` or `email`).
    #[error("unique value already exists: {0}")]
    Conflict(&'static str),
    /// A referenced organization or user does not exist.
    #[error("referenced record does not exist")]
    InvalidReference,
    /// Stored data could not be decoded into the domain model.
    #[error("stored provider data is invalid: {0}")]
    CorruptData(String),
    /// Database configuration or local setup failed.
    #[error("database configuration error: {0}")]
    Configuration(String),
}

/// Parameters for creating a provider record.
#[derive(Debug, Clone)]
pub struct NewProviderRecord {
    /// UUID string assigned by the caller.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Provider kind.
    pub kind: ProviderKind,
    /// Normalized base URL.
    pub base_url: String,
    /// Encrypted upstream API key.
    pub api_key_encrypted: String,
    /// Model names routed to this provider.
    pub models: Vec<String>,
    /// Whether traffic may be routed here.
    pub enabled: bool,
    /// Upstream timeout in seconds.
    pub timeout_secs: u64,
}

/// Parameters for replacing mutable fields of a provider record.
#[derive(Debug, Clone)]
pub struct UpdateProviderRecord {
    /// Display name.
    pub name: String,
    /// Provider kind.
    pub kind: ProviderKind,
    /// Normalized base URL.
    pub base_url: String,
    /// Encrypted upstream API key.
    pub api_key_encrypted: String,
    /// Model names routed to this provider.
    pub models: Vec<String>,
    /// Whether traffic may be routed here.
    pub enabled: bool,
    /// Upstream timeout in seconds.
    pub timeout_secs: u64,
}

/// Persisted provider row (with ciphertext instead of plaintext key).
#[derive(Debug, Clone)]
pub struct ProviderRecord {
    /// Stable identifier.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Provider kind.
    pub kind: ProviderKind,
    /// Normalized base URL.
    pub base_url: String,
    /// Encrypted upstream API key.
    pub api_key_encrypted: String,
    /// Model names routed to this provider.
    pub models: Vec<String>,
    /// Whether traffic may be routed here.
    pub enabled: bool,
    /// Upstream timeout in seconds.
    pub timeout_secs: u64,
    /// Creation timestamp.
    pub created_at: DateTime<Utc>,
    /// Last update timestamp.
    pub updated_at: DateTime<Utc>,
}

/// Parameters for creating an organization.
#[derive(Debug, Clone)]
pub struct NewOrganizationRecord {
    /// UUID string assigned by the caller.
    pub id: String,
    /// Organization name, unique case-insensitively.
    pub name: String,
    /// Short organization code, unique case-insensitively.
    pub code: String,
    /// Optional description.
    pub description: String,
    /// Whether the organization is active.
    pub enabled: bool,
    /// Hash of the generated gateway API key.
    pub api_key_hash: String,
    /// Masked hint for the generated gateway API key.
    pub api_key_masked: String,
    /// Providers associated with this organization.
    pub provider_ids: Vec<String>,
}

/// Parameters for replacing the mutable fields of an organization.
#[derive(Debug, Clone)]
pub struct UpdateOrganizationRecord {
    /// Organization name.
    pub name: String,
    /// Short organization code.
    pub code: String,
    /// Optional description.
    pub description: String,
    /// Whether the organization is active.
    pub enabled: bool,
    /// Providers associated with this organization.
    pub provider_ids: Vec<String>,
}

/// Persisted organization row.
#[derive(Debug, Clone)]
pub struct OrganizationRecord {
    /// Stable identifier.
    pub id: String,
    /// Organization name.
    pub name: String,
    /// Short organization code.
    pub code: String,
    /// Description.
    pub description: String,
    /// Whether the organization is active.
    pub enabled: bool,
    /// Hash of the generated gateway API key (never serialized).
    pub api_key_hash: String,
    /// Masked hint for the generated gateway API key.
    pub api_key_masked: String,
    /// Providers associated with this organization.
    pub provider_ids: Vec<String>,
    /// Creation timestamp.
    pub created_at: DateTime<Utc>,
    /// Last update timestamp.
    pub updated_at: DateTime<Utc>,
}

/// Parameters for creating a user (personnel) record.
#[derive(Debug, Clone)]
pub struct NewUserRecord {
    /// UUID string assigned by the caller.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Unique email address, compared case-insensitively.
    pub email: String,
    /// Phone number.
    pub phone: String,
    /// Role label.
    pub role: String,
    /// Optional organization membership.
    pub organization_id: Option<String>,
    /// Whether the user is active.
    pub enabled: bool,
    /// Hash of the generated gateway API key.
    pub api_key_hash: String,
    /// Masked hint for the generated gateway API key.
    pub api_key_masked: String,
    /// Providers associated with this user.
    pub provider_ids: Vec<String>,
}

/// Parameters for replacing the mutable fields of a user record.
#[derive(Debug, Clone)]
pub struct UpdateUserRecord {
    /// Display name.
    pub name: String,
    /// Unique email address.
    pub email: String,
    /// Phone number.
    pub phone: String,
    /// Role label.
    pub role: String,
    /// Optional organization membership.
    pub organization_id: Option<String>,
    /// Whether the user is active.
    pub enabled: bool,
    /// Providers associated with this user.
    pub provider_ids: Vec<String>,
}

/// Persisted user row with resolved organization name.
#[derive(Debug, Clone)]
pub struct UserRecord {
    /// Stable identifier.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Email address.
    pub email: String,
    /// Phone number.
    pub phone: String,
    /// Role label.
    pub role: String,
    /// Optional organization id.
    pub organization_id: Option<String>,
    /// Organization name resolved via join.
    pub organization_name: Option<String>,
    /// Whether the user is active.
    pub enabled: bool,
    /// Hash of the generated gateway API key (never serialized).
    pub api_key_hash: String,
    /// Masked hint for the generated gateway API key.
    pub api_key_masked: String,
    /// Providers associated with this user.
    pub provider_ids: Vec<String>,
    /// Creation timestamp.
    pub created_at: DateTime<Utc>,
    /// Last update timestamp.
    pub updated_at: DateTime<Utc>,
}

/// Parameters for creating an application.
#[derive(Debug, Clone)]
pub struct NewApplicationRecord {
    /// UUID string assigned by the caller.
    pub id: String,
    /// Application name, unique case-insensitively.
    pub name: String,
    /// Description.
    pub description: String,
    /// Optional owning organization.
    pub organization_id: Option<String>,
    /// Optional owner user.
    pub owner_id: Option<String>,
    /// Whether the application is active.
    pub enabled: bool,
    /// Hash of the generated gateway API key.
    pub api_key_hash: String,
    /// Masked hint for the generated gateway API key.
    pub api_key_masked: String,
    /// Providers associated with this application.
    pub provider_ids: Vec<String>,
}

/// Parameters for replacing the mutable fields of an application.
#[derive(Debug, Clone)]
pub struct UpdateApplicationRecord {
    /// Application name.
    pub name: String,
    /// Description.
    pub description: String,
    /// Optional owning organization.
    pub organization_id: Option<String>,
    /// Optional owner user.
    pub owner_id: Option<String>,
    /// Whether the application is active.
    pub enabled: bool,
    /// Providers associated with this application.
    pub provider_ids: Vec<String>,
}

/// Persisted application row with resolved organization and owner names.
#[derive(Debug, Clone)]
pub struct ApplicationRecord {
    /// Stable identifier.
    pub id: String,
    /// Application name.
    pub name: String,
    /// Description.
    pub description: String,
    /// Optional organization id.
    pub organization_id: Option<String>,
    /// Organization name resolved via join.
    pub organization_name: Option<String>,
    /// Optional owner user id.
    pub owner_id: Option<String>,
    /// Owner name resolved via join.
    pub owner_name: Option<String>,
    /// Whether the application is active.
    pub enabled: bool,
    /// Hash of the generated gateway API key (never serialized).
    pub api_key_hash: String,
    /// Masked hint for the generated gateway API key.
    pub api_key_masked: String,
    /// Providers associated with this application.
    pub provider_ids: Vec<String>,
    /// Creation timestamp.
    pub created_at: DateTime<Utc>,
    /// Last update timestamp.
    pub updated_at: DateTime<Utc>,
}

/// An enabled directory resource API key and the providers it may access.
#[derive(Debug, Clone)]
pub struct GatewayKeyRecord {
    /// SHA-256 based hash of the bearer key.
    pub key_hash: String,
    /// Associated provider identifiers.
    pub provider_ids: Vec<String>,
}

/// Parameters for creating an MCP server registration.
#[derive(Debug, Clone)]
pub struct NewMcpServerRecord {
    /// UUID string assigned by the caller.
    pub id: String,
    /// Unique technical name (lowercase slug).
    pub name: String,
    /// Optional description.
    pub description: String,
    /// Normalized MCP Streamable HTTP endpoint URL.
    pub url: String,
    /// AES-256-GCM ciphertext of the optional upstream bearer token.
    pub auth_token_encrypted: String,
    /// Whether the server is exposed on the data plane.
    pub enabled: bool,
    /// Per-request upstream timeout in seconds.
    pub timeout_secs: u64,
}

/// Parameters for replacing the mutable fields of an MCP server.
#[derive(Debug, Clone)]
pub struct UpdateMcpServerRecord {
    /// Unique technical name.
    pub name: String,
    /// Optional description.
    pub description: String,
    /// Normalized MCP endpoint URL.
    pub url: String,
    /// AES-256-GCM ciphertext of the optional upstream bearer token.
    pub auth_token_encrypted: String,
    /// Whether the server is exposed on the data plane.
    pub enabled: bool,
    /// Per-request upstream timeout in seconds.
    pub timeout_secs: u64,
    /// Reset cached tools when the endpoint/credentials changed.
    pub reset_tools: bool,
}

/// Persisted MCP server registration with encrypted token and cached tools.
#[derive(Debug, Clone)]
pub struct McpServerRecord {
    /// Stable identifier.
    pub id: String,
    /// Unique technical name.
    pub name: String,
    /// Optional description.
    pub description: String,
    /// Normalized MCP endpoint URL.
    pub url: String,
    /// Encrypted upstream bearer token (empty string when unset).
    pub auth_token_encrypted: String,
    /// Whether the server is exposed on the data plane.
    pub enabled: bool,
    /// Per-request upstream timeout in seconds.
    pub timeout_secs: u64,
    /// Last successfully discovered tools.
    pub tools: Vec<McpTool>,
    /// When tools were last discovered.
    pub tools_refreshed_at: Option<DateTime<Utc>>,
    /// Creation timestamp.
    pub created_at: DateTime<Utc>,
    /// Last update timestamp.
    pub updated_at: DateTime<Utc>,
}

/// Database backend selected by the `DATABASE_URL` scheme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DatabaseKind {
    /// Embedded SQLite database (`sqlite://...`).
    Sqlite,
    /// MySQL-compatible database (`mysql://...` or `mariadb://...`).
    MySql,
    /// PostgreSQL database (`postgres://...` or `postgresql://...`).
    Postgres,
}

impl DatabaseKind {
    /// Detect the backend from a connection URL scheme.
    pub fn from_url(database_url: &str) -> Result<Self, StorageError> {
        let trimmed = database_url.trim();
        if trimmed.starts_with("sqlite:") {
            Ok(Self::Sqlite)
        } else if trimmed.starts_with("mysql:") || trimmed.starts_with("mariadb:") {
            Ok(Self::MySql)
        } else if trimmed.starts_with("postgres:") || trimmed.starts_with("postgresql:") {
            Ok(Self::Postgres)
        } else {
            Err(StorageError::Configuration(
                "DATABASE_URL 仅支持 sqlite://、mysql://、mariadb://、postgres:// 或 postgresql:// 前缀".to_owned(),
            ))
        }
    }

    /// Human-readable backend name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sqlite => "sqlite",
            Self::MySql => "mysql",
            Self::Postgres => "postgresql",
        }
    }

    fn adapt_sql<'a>(self, query: &'a str) -> Cow<'a, str> {
        if self != Self::Postgres {
            return Cow::Borrowed(query);
        }
        let mut adapted = String::with_capacity(query.len() + 16);
        let mut parameter = 1usize;
        for character in query.chars() {
            if character == '?' {
                adapted.push('$');
                adapted.push_str(&parameter.to_string());
                parameter += 1;
            } else {
                adapted.push(character);
            }
        }
        Cow::Owned(adapted)
    }
}

/// Database-backed configuration store.
#[derive(Debug, Clone)]
pub struct DatabaseStore {
    pool: Pool<Any>,
    kind: DatabaseKind,
}

impl DatabaseStore {
    /// Connect to SQLite, MySQL/MariaDB or PostgreSQL based on the
    /// `DATABASE_URL` scheme. SQLite database files and parent directories are
    /// created automatically; remote databases must already exist.
    pub async fn connect(database_url: &str) -> Result<Self, StorageError> {
        let database_url = database_url.trim();
        if database_url.is_empty() {
            return Err(StorageError::Configuration(
                "DATABASE_URL 不能为空".to_owned(),
            ));
        }
        let kind = DatabaseKind::from_url(database_url)?;
        sqlx::any::install_default_drivers();
        let memory = kind == DatabaseKind::Sqlite && sqlite_is_memory(database_url);
        if kind == DatabaseKind::Sqlite && !memory {
            prepare_sqlite_directory(database_url)?;
        }
        let mut options = AnyConnectOptions::from_str(database_url)?;
        if kind == DatabaseKind::Sqlite
            && !memory
            && !options
                .database_url
                .query_pairs()
                .any(|(key, _)| key == "mode")
        {
            options
                .database_url
                .query_pairs_mut()
                .append_pair("mode", "rwc");
        }
        let max_connections = if kind == DatabaseKind::Sqlite {
            if memory { 1 } else { 8 }
        } else {
            10
        };
        let pool = AnyPoolOptions::new()
            .max_connections(max_connections)
            .acquire_timeout(Duration::from_secs(10))
            .connect_with(options)
            .await?;
        Ok(Self { pool, kind })
    }

    /// Selected database backend.
    pub fn kind(&self) -> DatabaseKind {
        self.kind
    }

    /// Run embedded migrations for the selected database backend.
    pub async fn migrate(&self) -> Result<(), StorageError> {
        let result = match self.kind {
            DatabaseKind::Sqlite => sqlx::migrate!("../../migrations").run(&self.pool).await,
            DatabaseKind::MySql => {
                sqlx::migrate!("../../migrations/mysql")
                    .run(&self.pool)
                    .await
            }
            DatabaseKind::Postgres => {
                sqlx::migrate!("../../migrations/postgres")
                    .run(&self.pool)
                    .await
            }
        };
        result.map_err(|error| StorageError::Migration(error.to_string()))
    }

    /// Adapt `?` placeholders to the active backend (`$n` on PostgreSQL).
    fn sql<'a>(&self, query: &'a str) -> Cow<'a, str> {
        self.kind.adapt_sql(query)
    }

    /// List all providers, newest first.
    pub async fn list_providers(&self) -> Result<Vec<ProviderRecord>, StorageError> {
        let rows = sqlx::query(&self.sql(
            "SELECT id, name, kind, base_url, api_key_encrypted, models, enabled, timeout_secs, created_at, updated_at \
             FROM providers ORDER BY created_at DESC, id ASC",
        ))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(row_to_record).collect()
    }

    /// Fetch a provider by id.
    pub async fn get_provider(&self, id: &str) -> Result<Option<ProviderRecord>, StorageError> {
        let row = sqlx::query(&self.sql(
            "SELECT id, name, kind, base_url, api_key_encrypted, models, enabled, timeout_secs, created_at, updated_at \
             FROM providers WHERE id = ?",
        ))
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(row_to_record).transpose()
    }

    /// Insert a provider. Fails with [`StorageError::NameConflict`] on duplicate names.
    pub async fn create_provider(
        &self,
        new: &NewProviderRecord,
    ) -> Result<ProviderRecord, StorageError> {
        let now = Utc::now();
        let now_text = format_timestamp(now);
        let models = serde_json::to_string(&new.models)
            .map_err(|error| StorageError::CorruptData(error.to_string()))?;
        let result = sqlx::query(&self.sql(
            "INSERT INTO providers (id, name, kind, base_url, api_key_encrypted, models, enabled, timeout_secs, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        ))
        .bind(&new.id)
        .bind(&new.name)
        .bind(new.kind.as_str())
        .bind(&new.base_url)
        .bind(&new.api_key_encrypted)
        .bind(&models)
        .bind(bool_to_i64(new.enabled))
        .bind(new.timeout_secs as i64)
        .bind(&now_text)
        .bind(&now_text)
        .execute(&self.pool)
        .await;

        if let Err(error) = result {
            return Err(map_write_error(error));
        }
        self.get_provider(&new.id)
            .await?
            .ok_or_else(|| StorageError::CorruptData("provider missing after insert".to_owned()))
    }

    /// Replace mutable fields of a provider. Returns `None` if it does not exist.
    pub async fn update_provider(
        &self,
        id: &str,
        update: &UpdateProviderRecord,
    ) -> Result<Option<ProviderRecord>, StorageError> {
        let now_text = format_timestamp(Utc::now());
        let models = serde_json::to_string(&update.models)
            .map_err(|error| StorageError::CorruptData(error.to_string()))?;
        let result = sqlx::query(&self.sql(
            "UPDATE providers SET name = ?, kind = ?, base_url = ?, api_key_encrypted = ?, models = ?, enabled = ?, timeout_secs = ?, updated_at = ? \
             WHERE id = ?",
        ))
        .bind(&update.name)
        .bind(update.kind.as_str())
        .bind(&update.base_url)
        .bind(&update.api_key_encrypted)
        .bind(&models)
        .bind(bool_to_i64(update.enabled))
        .bind(update.timeout_secs as i64)
        .bind(&now_text)
        .bind(id)
        .execute(&self.pool)
        .await;

        let affected = match result {
            Ok(done) => done.rows_affected(),
            Err(error) => return Err(map_write_error(error)),
        };
        if affected == 0 {
            return Ok(None);
        }
        self.get_provider(id).await
    }

    /// Delete a provider. Returns `true` when a row was removed.
    pub async fn delete_provider(&self, id: &str) -> Result<bool, StorageError> {
        let result = sqlx::query(&self.sql("DELETE FROM providers WHERE id = ?"))
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected() > 0)
    }

    /// List all organizations, newest first.
    pub async fn list_organizations(&self) -> Result<Vec<OrganizationRecord>, StorageError> {
        let rows = sqlx::query(&self.sql(
            "SELECT id, name, code, description, enabled, api_key_hash, api_key_masked, created_at, updated_at \
             FROM organizations ORDER BY created_at DESC, id ASC",
        ))
        .fetch_all(&self.pool)
        .await?;
        let links = self.load_all_organization_provider_links().await?;
        rows.iter()
            .map(|row| {
                let id = row_string(row, "id")?;
                let provider_ids = links.get(&id).cloned().unwrap_or_default();
                row_to_organization(row, provider_ids)
            })
            .collect()
    }

    /// Fetch an organization by id.
    pub async fn get_organization(
        &self,
        id: &str,
    ) -> Result<Option<OrganizationRecord>, StorageError> {
        let row = sqlx::query(&self.sql(
            "SELECT id, name, code, description, enabled, api_key_hash, api_key_masked, created_at, updated_at \
             FROM organizations WHERE id = ?",
        ))
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let provider_ids = self.load_organization_provider_links(id).await?;
        row_to_organization(&row, provider_ids).map(Some)
    }

    /// Insert an organization and its provider links. Fails with
    /// [`StorageError::Conflict`] on duplicate name or code.
    pub async fn create_organization(
        &self,
        new: &NewOrganizationRecord,
    ) -> Result<OrganizationRecord, StorageError> {
        let now_text = format_timestamp(Utc::now());
        let mut tx = self.pool.begin().await?;
        sqlx::query(&self.sql(
            "INSERT INTO organizations (id, name, code, description, enabled, api_key_hash, api_key_masked, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        ))
        .bind(&new.id)
        .bind(&new.name)
        .bind(&new.code)
        .bind(&new.description)
        .bind(bool_to_i64(new.enabled))
        .bind(&new.api_key_hash)
        .bind(&new.api_key_masked)
        .bind(&now_text)
        .bind(&now_text)
        .execute(&mut *tx)
        .await
        .map_err(map_directory_write_error)?;
        for provider_id in &new.provider_ids {
            sqlx::query(&self.sql(
                "INSERT INTO organization_providers (organization_id, provider_id) VALUES (?, ?)",
            ))
            .bind(&new.id)
            .bind(provider_id)
            .execute(&mut *tx)
            .await
            .map_err(map_directory_write_error)?;
        }
        tx.commit().await?;
        self.get_organization(&new.id).await?.ok_or_else(|| {
            StorageError::CorruptData("organization missing after insert".to_owned())
        })
    }

    /// Replace mutable fields and provider links of an organization. Returns
    /// `None` if missing.
    pub async fn update_organization(
        &self,
        id: &str,
        update: &UpdateOrganizationRecord,
    ) -> Result<Option<OrganizationRecord>, StorageError> {
        let now_text = format_timestamp(Utc::now());
        let mut tx = self.pool.begin().await?;
        let result = sqlx::query(&self.sql(
            "UPDATE organizations SET name = ?, code = ?, description = ?, enabled = ?, updated_at = ? \
             WHERE id = ?",
        ))
        .bind(&update.name)
        .bind(&update.code)
        .bind(&update.description)
        .bind(bool_to_i64(update.enabled))
        .bind(&now_text)
        .bind(id)
        .execute(&mut *tx)
        .await;
        let affected = result.map_err(map_directory_write_error)?.rows_affected();
        if affected == 0 {
            tx.rollback().await?;
            return Ok(None);
        }
        sqlx::query(&self.sql("DELETE FROM organization_providers WHERE organization_id = ?"))
            .bind(id)
            .execute(&mut *tx)
            .await?;
        for provider_id in &update.provider_ids {
            sqlx::query(&self.sql(
                "INSERT INTO organization_providers (organization_id, provider_id) VALUES (?, ?)",
            ))
            .bind(id)
            .bind(provider_id)
            .execute(&mut *tx)
            .await
            .map_err(map_directory_write_error)?;
        }
        tx.commit().await?;
        self.get_organization(id).await
    }

    /// Delete an organization. Dependent users/applications keep existing with
    /// their organization reference cleared, and provider links are removed.
    /// Returns `true` when a row was removed.
    pub async fn delete_organization(&self, id: &str) -> Result<bool, StorageError> {
        let result = sqlx::query(&self.sql("DELETE FROM organizations WHERE id = ?"))
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected() > 0)
    }

    /// List all users, newest first, with resolved organization names.
    pub async fn list_users(&self) -> Result<Vec<UserRecord>, StorageError> {
        let rows = sqlx::query(&self.sql(
            "SELECT u.id, u.name, u.email, u.phone, u.role, u.organization_id, \
                    o.name AS organization_name, u.enabled, u.api_key_hash, u.api_key_masked, \
                    u.created_at, u.updated_at \
             FROM users u LEFT JOIN organizations o ON o.id = u.organization_id \
             ORDER BY u.created_at DESC, u.id ASC",
        ))
        .fetch_all(&self.pool)
        .await?;
        let links = self.load_all_user_provider_links().await?;
        rows.iter()
            .map(|row| {
                let id = row_string(row, "id")?;
                let provider_ids = links.get(&id).cloned().unwrap_or_default();
                row_to_user(row, provider_ids)
            })
            .collect()
    }

    /// Fetch a user by id with the resolved organization name.
    pub async fn get_user(&self, id: &str) -> Result<Option<UserRecord>, StorageError> {
        let row = sqlx::query(&self.sql(
            "SELECT u.id, u.name, u.email, u.phone, u.role, u.organization_id, \
                    o.name AS organization_name, u.enabled, u.api_key_hash, u.api_key_masked, \
                    u.created_at, u.updated_at \
             FROM users u LEFT JOIN organizations o ON o.id = u.organization_id \
             WHERE u.id = ?",
        ))
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let provider_ids = self.load_user_provider_links(id).await?;
        row_to_user(&row, provider_ids).map(Some)
    }

    /// Insert a user with provider links. Fails with [`StorageError::Conflict`]
    /// on duplicate email and [`StorageError::InvalidReference`] for unknown
    /// organizations.
    pub async fn create_user(&self, new: &NewUserRecord) -> Result<UserRecord, StorageError> {
        let now_text = format_timestamp(Utc::now());
        let mut tx = self.pool.begin().await?;
        sqlx::query(&self.sql(
            "INSERT INTO users (id, name, email, phone, role, organization_id, enabled, api_key_hash, api_key_masked, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        ))
        .bind(&new.id)
        .bind(&new.name)
        .bind(&new.email)
        .bind(&new.phone)
        .bind(&new.role)
        .bind(&new.organization_id)
        .bind(bool_to_i64(new.enabled))
        .bind(&new.api_key_hash)
        .bind(&new.api_key_masked)
        .bind(&now_text)
        .bind(&now_text)
        .execute(&mut *tx)
        .await
        .map_err(map_directory_write_error)?;
        for provider_id in &new.provider_ids {
            sqlx::query(
                &self.sql("INSERT INTO user_providers (user_id, provider_id) VALUES (?, ?)"),
            )
            .bind(&new.id)
            .bind(provider_id)
            .execute(&mut *tx)
            .await
            .map_err(map_directory_write_error)?;
        }
        tx.commit().await?;
        self.get_user(&new.id)
            .await?
            .ok_or_else(|| StorageError::CorruptData("user missing after insert".to_owned()))
    }

    /// Replace mutable fields and provider links of a user. Returns `None` if missing.
    pub async fn update_user(
        &self,
        id: &str,
        update: &UpdateUserRecord,
    ) -> Result<Option<UserRecord>, StorageError> {
        let now_text = format_timestamp(Utc::now());
        let mut tx = self.pool.begin().await?;
        let result = sqlx::query(&self.sql(
            "UPDATE users SET name = ?, email = ?, phone = ?, role = ?, organization_id = ?, enabled = ?, updated_at = ? \
             WHERE id = ?",
        ))
        .bind(&update.name)
        .bind(&update.email)
        .bind(&update.phone)
        .bind(&update.role)
        .bind(&update.organization_id)
        .bind(bool_to_i64(update.enabled))
        .bind(&now_text)
        .bind(id)
        .execute(&mut *tx)
        .await;
        let affected = result.map_err(map_directory_write_error)?.rows_affected();
        if affected == 0 {
            tx.rollback().await?;
            return Ok(None);
        }
        sqlx::query(&self.sql("DELETE FROM user_providers WHERE user_id = ?"))
            .bind(id)
            .execute(&mut *tx)
            .await?;
        for provider_id in &update.provider_ids {
            sqlx::query(
                &self.sql("INSERT INTO user_providers (user_id, provider_id) VALUES (?, ?)"),
            )
            .bind(id)
            .bind(provider_id)
            .execute(&mut *tx)
            .await
            .map_err(map_directory_write_error)?;
        }
        tx.commit().await?;
        self.get_user(id).await
    }

    /// Delete a user. Owned applications keep existing with `owner_id` cleared,
    /// and provider links are removed.
    pub async fn delete_user(&self, id: &str) -> Result<bool, StorageError> {
        let result = sqlx::query(&self.sql("DELETE FROM users WHERE id = ?"))
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected() > 0)
    }

    /// List all applications, newest first, with resolved organization and
    /// owner names.
    pub async fn list_applications(&self) -> Result<Vec<ApplicationRecord>, StorageError> {
        let rows = sqlx::query(&self.sql(
            "SELECT a.id, a.name, a.description, a.organization_id, o.name AS organization_name, \
                    a.owner_id, u.name AS owner_name, a.enabled, a.api_key_hash, a.api_key_masked, \
                    a.created_at, a.updated_at \
             FROM applications a \
             LEFT JOIN organizations o ON o.id = a.organization_id \
             LEFT JOIN users u ON u.id = a.owner_id \
             ORDER BY a.created_at DESC, a.id ASC",
        ))
        .fetch_all(&self.pool)
        .await?;
        let links = self.load_all_application_provider_links().await?;
        rows.iter()
            .map(|row| {
                let id = row_string(row, "id")?;
                let provider_ids = links.get(&id).cloned().unwrap_or_default();
                row_to_application(row, provider_ids)
            })
            .collect()
    }

    /// Fetch an application by id with resolved organization and owner names.
    pub async fn get_application(
        &self,
        id: &str,
    ) -> Result<Option<ApplicationRecord>, StorageError> {
        let row = sqlx::query(&self.sql(
            "SELECT a.id, a.name, a.description, a.organization_id, o.name AS organization_name, \
                    a.owner_id, u.name AS owner_name, a.enabled, a.api_key_hash, a.api_key_masked, \
                    a.created_at, a.updated_at \
             FROM applications a \
             LEFT JOIN organizations o ON o.id = a.organization_id \
             LEFT JOIN users u ON u.id = a.owner_id \
             WHERE a.id = ?",
        ))
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let provider_ids = self.load_application_provider_links(id).await?;
        row_to_application(&row, provider_ids).map(Some)
    }

    /// Insert an application with provider links. Fails with
    /// [`StorageError::Conflict`] on duplicate names and
    /// [`StorageError::InvalidReference`] for unknown organizations or owners.
    pub async fn create_application(
        &self,
        new: &NewApplicationRecord,
    ) -> Result<ApplicationRecord, StorageError> {
        let now_text = format_timestamp(Utc::now());
        let mut tx = self.pool.begin().await?;
        sqlx::query(&self.sql(
            "INSERT INTO applications (id, name, description, organization_id, owner_id, enabled, api_key_hash, api_key_masked, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        ))
        .bind(&new.id)
        .bind(&new.name)
        .bind(&new.description)
        .bind(&new.organization_id)
        .bind(&new.owner_id)
        .bind(bool_to_i64(new.enabled))
        .bind(&new.api_key_hash)
        .bind(&new.api_key_masked)
        .bind(&now_text)
        .bind(&now_text)
        .execute(&mut *tx)
        .await
        .map_err(map_directory_write_error)?;
        for provider_id in &new.provider_ids {
            sqlx::query(&self.sql(
                "INSERT INTO application_providers (application_id, provider_id) VALUES (?, ?)",
            ))
            .bind(&new.id)
            .bind(provider_id)
            .execute(&mut *tx)
            .await
            .map_err(map_directory_write_error)?;
        }
        tx.commit().await?;
        self.get_application(&new.id)
            .await?
            .ok_or_else(|| StorageError::CorruptData("application missing after insert".to_owned()))
    }

    /// Replace mutable fields and provider links of an application. Returns
    /// `None` if missing.
    pub async fn update_application(
        &self,
        id: &str,
        update: &UpdateApplicationRecord,
    ) -> Result<Option<ApplicationRecord>, StorageError> {
        let now_text = format_timestamp(Utc::now());
        let mut tx = self.pool.begin().await?;
        let result = sqlx::query(&self.sql(
            "UPDATE applications SET name = ?, description = ?, organization_id = ?, owner_id = ?, enabled = ?, updated_at = ? \
             WHERE id = ?",
        ))
        .bind(&update.name)
        .bind(&update.description)
        .bind(&update.organization_id)
        .bind(&update.owner_id)
        .bind(bool_to_i64(update.enabled))
        .bind(&now_text)
        .bind(id)
        .execute(&mut *tx)
        .await;
        let affected = result.map_err(map_directory_write_error)?.rows_affected();
        if affected == 0 {
            tx.rollback().await?;
            return Ok(None);
        }
        sqlx::query(&self.sql("DELETE FROM application_providers WHERE application_id = ?"))
            .bind(id)
            .execute(&mut *tx)
            .await?;
        for provider_id in &update.provider_ids {
            sqlx::query(&self.sql(
                "INSERT INTO application_providers (application_id, provider_id) VALUES (?, ?)",
            ))
            .bind(id)
            .bind(provider_id)
            .execute(&mut *tx)
            .await
            .map_err(map_directory_write_error)?;
        }
        tx.commit().await?;
        self.get_application(id).await
    }

    /// Delete an application. Returns `true` when a row was removed.
    pub async fn delete_application(&self, id: &str) -> Result<bool, StorageError> {
        let result = sqlx::query(&self.sql("DELETE FROM applications WHERE id = ?"))
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected() > 0)
    }

    /// List all registered MCP servers, newest first.
    pub async fn list_mcp_servers(&self) -> Result<Vec<McpServerRecord>, StorageError> {
        let rows = sqlx::query(&self.sql(
            "SELECT id, name, description, url, auth_token_encrypted, enabled, timeout_secs, \
                    tools_json, tools_refreshed_at, created_at, updated_at \
             FROM mcp_servers ORDER BY created_at DESC, id ASC",
        ))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(row_to_mcp_server).collect()
    }

    /// Fetch an MCP server by id.
    pub async fn get_mcp_server(&self, id: &str) -> Result<Option<McpServerRecord>, StorageError> {
        let row = sqlx::query(&self.sql(
            "SELECT id, name, description, url, auth_token_encrypted, enabled, timeout_secs, \
                    tools_json, tools_refreshed_at, created_at, updated_at \
             FROM mcp_servers WHERE id = ?",
        ))
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(row_to_mcp_server).transpose()
    }

    /// Insert an MCP server. Fails with [`StorageError::Conflict`] on duplicate names.
    pub async fn create_mcp_server(
        &self,
        new: &NewMcpServerRecord,
    ) -> Result<McpServerRecord, StorageError> {
        let now_text = format_timestamp(Utc::now());
        sqlx::query(&self.sql(
            "INSERT INTO mcp_servers (id, name, description, url, auth_token_encrypted, enabled, timeout_secs, tools_json, tools_refreshed_at, created_at, updated_at) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        ))
        .bind(&new.id)
        .bind(&new.name)
        .bind(&new.description)
        .bind(&new.url)
        .bind(&new.auth_token_encrypted)
        .bind(bool_to_i64(new.enabled))
        .bind(new.timeout_secs as i64)
        .bind("[]")
        .bind(Option::<String>::None)
        .bind(&now_text)
        .bind(&now_text)
        .execute(&self.pool)
        .await
        .map_err(map_directory_write_error)?;
        self.get_mcp_server(&new.id)
            .await?
            .ok_or_else(|| StorageError::CorruptData("MCP server missing after insert".to_owned()))
    }

    /// Replace mutable fields of an MCP server. Returns `None` if missing.
    pub async fn update_mcp_server(
        &self,
        id: &str,
        update: &UpdateMcpServerRecord,
    ) -> Result<Option<McpServerRecord>, StorageError> {
        let now_text = format_timestamp(Utc::now());
        let result = if update.reset_tools {
            sqlx::query(&self.sql(
                "UPDATE mcp_servers SET name = ?, description = ?, url = ?, auth_token_encrypted = ?, enabled = ?, timeout_secs = ?, \
                        tools_json = '[]', tools_refreshed_at = NULL, updated_at = ? WHERE id = ?",
            ))
            .bind(&update.name)
            .bind(&update.description)
            .bind(&update.url)
            .bind(&update.auth_token_encrypted)
            .bind(bool_to_i64(update.enabled))
            .bind(update.timeout_secs as i64)
            .bind(&now_text)
            .bind(id)
            .execute(&self.pool)
            .await
        } else {
            sqlx::query(&self.sql(
                "UPDATE mcp_servers SET name = ?, description = ?, url = ?, auth_token_encrypted = ?, enabled = ?, timeout_secs = ?, \
                        updated_at = ? WHERE id = ?",
            ))
            .bind(&update.name)
            .bind(&update.description)
            .bind(&update.url)
            .bind(&update.auth_token_encrypted)
            .bind(bool_to_i64(update.enabled))
            .bind(update.timeout_secs as i64)
            .bind(&now_text)
            .bind(id)
            .execute(&self.pool)
            .await
        };
        let affected = result.map_err(map_directory_write_error)?.rows_affected();
        if affected == 0 {
            return Ok(None);
        }
        self.get_mcp_server(id).await
    }

    /// Persist discovered tools and the refresh timestamp. Returns `None` if missing.
    pub async fn replace_mcp_server_tools(
        &self,
        id: &str,
        tools: &[McpTool],
        refreshed_at: DateTime<Utc>,
    ) -> Result<Option<McpServerRecord>, StorageError> {
        let tools_json = serde_json::to_string(tools)
            .map_err(|error| StorageError::CorruptData(error.to_string()))?;
        let now_text = format_timestamp(Utc::now());
        let refreshed_text = format_timestamp(refreshed_at);
        let result = sqlx::query(&self.sql(
            "UPDATE mcp_servers SET tools_json = ?, tools_refreshed_at = ?, updated_at = ? WHERE id = ?",
        ))
        .bind(&tools_json)
        .bind(&refreshed_text)
        .bind(&now_text)
        .bind(id)
        .execute(&self.pool)
        .await
        .map_err(map_directory_write_error)?;
        if result.rows_affected() == 0 {
            return Ok(None);
        }
        self.get_mcp_server(id).await
    }

    /// Delete an MCP server. Returns `true` when a row was removed.
    pub async fn delete_mcp_server(&self, id: &str) -> Result<bool, StorageError> {
        let result = sqlx::query(&self.sql("DELETE FROM mcp_servers WHERE id = ?"))
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected() > 0)
    }

    /// List every enabled directory resource API key with its scoped provider ids.
    pub async fn list_gateway_keys(&self) -> Result<Vec<GatewayKeyRecord>, StorageError> {
        let mut keys = Vec::new();

        let rows = sqlx::query(&self.sql(
            "SELECT id, api_key_hash FROM organizations WHERE enabled = 1 AND api_key_hash <> ''",
        ))
        .fetch_all(&self.pool)
        .await?;
        let links = self.load_all_organization_provider_links().await?;
        collect_key_rows(rows, &links, &mut keys)?;

        let rows = sqlx::query(
            &self
                .sql("SELECT id, api_key_hash FROM users WHERE enabled = 1 AND api_key_hash <> ''"),
        )
        .fetch_all(&self.pool)
        .await?;
        let links = self.load_all_user_provider_links().await?;
        collect_key_rows(rows, &links, &mut keys)?;

        let rows = sqlx::query(&self.sql(
            "SELECT id, api_key_hash FROM applications WHERE enabled = 1 AND api_key_hash <> ''",
        ))
        .fetch_all(&self.pool)
        .await?;
        let links = self.load_all_application_provider_links().await?;
        collect_key_rows(rows, &links, &mut keys)?;

        Ok(keys)
    }

    async fn load_all_organization_provider_links(
        &self,
    ) -> Result<HashMap<String, Vec<String>>, StorageError> {
        let rows = sqlx::query(&self.sql(
            "SELECT organization_id AS owner_id, provider_id FROM organization_providers \
             ORDER BY organization_id, provider_id",
        ))
        .fetch_all(&self.pool)
        .await?;
        collect_link_rows(rows)
    }

    async fn load_all_user_provider_links(
        &self,
    ) -> Result<HashMap<String, Vec<String>>, StorageError> {
        let rows = sqlx::query(&self.sql(
            "SELECT user_id AS owner_id, provider_id FROM user_providers ORDER BY user_id, provider_id",
        ))
        .fetch_all(&self.pool)
        .await?;
        collect_link_rows(rows)
    }

    async fn load_all_application_provider_links(
        &self,
    ) -> Result<HashMap<String, Vec<String>>, StorageError> {
        let rows = sqlx::query(&self.sql(
            "SELECT application_id AS owner_id, provider_id FROM application_providers \
             ORDER BY application_id, provider_id",
        ))
        .fetch_all(&self.pool)
        .await?;
        collect_link_rows(rows)
    }

    async fn load_organization_provider_links(
        &self,
        organization_id: &str,
    ) -> Result<Vec<String>, StorageError> {
        let rows = sqlx::query(&self.sql(
            "SELECT provider_id FROM organization_providers WHERE organization_id = ? \
             ORDER BY provider_id",
        ))
        .bind(organization_id)
        .fetch_all(&self.pool)
        .await?;
        collect_provider_ids(rows)
    }

    async fn load_user_provider_links(&self, user_id: &str) -> Result<Vec<String>, StorageError> {
        let rows =
            sqlx::query(&self.sql(
                "SELECT provider_id FROM user_providers WHERE user_id = ? ORDER BY provider_id",
            ))
            .bind(user_id)
            .fetch_all(&self.pool)
            .await?;
        collect_provider_ids(rows)
    }

    async fn load_application_provider_links(
        &self,
        application_id: &str,
    ) -> Result<Vec<String>, StorageError> {
        let rows = sqlx::query(&self.sql(
            "SELECT provider_id FROM application_providers WHERE application_id = ? \
             ORDER BY provider_id",
        ))
        .bind(application_id)
        .fetch_all(&self.pool)
        .await?;
        collect_provider_ids(rows)
    }
}

/// Convert a stored record into the runtime configuration using a decryption
/// callback. Kept generic so storage stays independent from crypto details
/// while callers can centralize decryption error handling.
pub fn decrypt_record<F>(record: ProviderRecord, decrypt: F) -> Result<ProviderConfig, StorageError>
where
    F: FnOnce(&str) -> Result<String, String>,
{
    let api_key = decrypt(&record.api_key_encrypted).map_err(StorageError::CorruptData)?;
    Ok(ProviderConfig {
        id: record.id,
        name: record.name,
        kind: record.kind,
        base_url: record.base_url,
        api_key: gateway_core::crypto::SecretString::new(api_key),
        models: record.models,
        enabled: record.enabled,
        timeout_secs: record.timeout_secs,
        created_at: record.created_at,
        updated_at: record.updated_at,
    })
}

/// Convert a persisted MCP server record into the decrypted runtime config.
pub fn decrypt_mcp_record<F>(
    record: McpServerRecord,
    decrypt: F,
) -> Result<gateway_core::model::McpServerConfig, StorageError>
where
    F: FnOnce(&str) -> Result<String, String>,
{
    let auth_token = if record.auth_token_encrypted.is_empty() {
        String::new()
    } else {
        decrypt(&record.auth_token_encrypted).map_err(StorageError::CorruptData)?
    };
    Ok(gateway_core::model::McpServerConfig {
        id: record.id,
        name: record.name,
        url: record.url,
        description: record.description,
        auth_token: gateway_core::crypto::SecretString::new(auth_token),
        enabled: record.enabled,
        timeout_secs: record.timeout_secs,
        tools: record.tools,
        tools_refreshed_at: record.tools_refreshed_at,
        created_at: record.created_at,
        updated_at: record.updated_at,
    })
}

fn row_string(row: &AnyRow, column: &str) -> Result<String, StorageError> {
    if row.try_get_raw(column)?.type_info().kind() == AnyTypeInfoKind::Blob {
        let bytes: Vec<u8> = row.try_get(column)?;
        return String::from_utf8(bytes).map_err(|error| {
            StorageError::CorruptData(format!("column `{column}` is not valid UTF-8: {error}"))
        });
    }
    Ok(row.try_get(column)?)
}

fn collect_link_rows(rows: Vec<AnyRow>) -> Result<HashMap<String, Vec<String>>, StorageError> {
    let mut links: HashMap<String, Vec<String>> = HashMap::new();
    for row in rows {
        let owner_id = row_string(&row, "owner_id")?;
        let provider_id = row_string(&row, "provider_id")?;
        links.entry(owner_id).or_default().push(provider_id);
    }
    Ok(links)
}

fn collect_provider_ids(rows: Vec<AnyRow>) -> Result<Vec<String>, StorageError> {
    let mut provider_ids = Vec::with_capacity(rows.len());
    for row in rows {
        provider_ids.push(row_string(&row, "provider_id")?);
    }
    Ok(provider_ids)
}

fn collect_key_rows(
    rows: Vec<AnyRow>,
    links: &HashMap<String, Vec<String>>,
    keys: &mut Vec<GatewayKeyRecord>,
) -> Result<(), StorageError> {
    for row in rows {
        let id = row_string(&row, "id")?;
        let key_hash = row_string(&row, "api_key_hash")?;
        keys.push(GatewayKeyRecord {
            key_hash,
            provider_ids: links.get(&id).cloned().unwrap_or_default(),
        });
    }
    Ok(())
}

fn sqlite_is_memory(database_url: &str) -> bool {
    let trimmed = database_url.trim();
    let mut parts = trimmed.splitn(2, '?');
    let path = parts
        .next()
        .unwrap_or_default()
        .trim_start_matches("sqlite://")
        .trim_start_matches("sqlite:");
    if path == ":memory:" {
        return true;
    }
    parts.next().is_some_and(|query| {
        query
            .split('&')
            .any(|pair| pair.eq_ignore_ascii_case("mode=memory"))
    })
}

fn prepare_sqlite_directory(database_url: &str) -> Result<(), StorageError> {
    let raw = database_url
        .trim()
        .strip_prefix("sqlite://")
        .or_else(|| database_url.trim().strip_prefix("sqlite:"))
        .unwrap_or(database_url.trim());
    let path = raw.split('?').next().unwrap_or(raw);
    if path.is_empty() || path == ":memory:" {
        return Ok(());
    }
    if let Some(parent) = Path::new(path).parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|error| {
            StorageError::CorruptData(format!("cannot create database directory: {error}"))
        })?;
    }
    Ok(())
}

fn bool_to_i64(value: bool) -> i64 {
    i64::from(value)
}

fn i64_to_bool(value: i64) -> Result<bool, StorageError> {
    match value {
        0 => Ok(false),
        1 => Ok(true),
        other => Err(StorageError::CorruptData(format!(
            "invalid enabled flag: {other}"
        ))),
    }
}

fn format_timestamp(value: DateTime<Utc>) -> String {
    value.to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn parse_timestamp(raw: &str) -> Result<DateTime<Utc>, StorageError> {
    DateTime::parse_from_rfc3339(raw)
        .map(|value| value.with_timezone(&Utc))
        .map_err(|error| StorageError::CorruptData(format!("invalid timestamp: {error}")))
}

fn row_to_record(row: &AnyRow) -> Result<ProviderRecord, StorageError> {
    let kind_raw = row_string(row, "kind")?;
    let kind = ProviderKind::parse(&kind_raw)
        .ok_or_else(|| StorageError::CorruptData(format!("unknown provider kind `{kind_raw}`")))?;
    let models_raw = row_string(row, "models")?;
    let models: Vec<String> = serde_json::from_str(&models_raw)
        .map_err(|error| StorageError::CorruptData(format!("invalid models JSON: {error}")))?;
    let timeout_raw: i64 = row.try_get("timeout_secs")?;
    let timeout_secs = u64::try_from(timeout_raw)
        .map_err(|_| StorageError::CorruptData("negative timeout_secs".to_owned()))?;
    let created_raw = row_string(row, "created_at")?;
    let updated_raw = row_string(row, "updated_at")?;
    Ok(ProviderRecord {
        id: row_string(row, "id")?,
        name: row_string(row, "name")?,
        kind,
        base_url: row_string(row, "base_url")?,
        api_key_encrypted: row_string(row, "api_key_encrypted")?,
        models,
        enabled: i64_to_bool(row.try_get("enabled")?)?,
        timeout_secs,
        created_at: parse_timestamp(&created_raw)?,
        updated_at: parse_timestamp(&updated_raw)?,
    })
}

fn row_to_mcp_server(row: &AnyRow) -> Result<McpServerRecord, StorageError> {
    let timeout_raw: i64 = row.try_get("timeout_secs")?;
    let timeout_secs = u64::try_from(timeout_raw)
        .map_err(|_| StorageError::CorruptData("negative timeout_secs".to_owned()))?;
    let tools_raw = row_string(row, "tools_json")?;
    let tools: Vec<McpTool> = serde_json::from_str(&tools_raw)
        .map_err(|error| StorageError::CorruptData(format!("invalid MCP tools JSON: {error}")))?;
    let refreshed_raw = row.try_get::<Option<String>, _>("tools_refreshed_at")?;
    let tools_refreshed_at = refreshed_raw.as_deref().map(parse_timestamp).transpose()?;
    let created_raw = row_string(row, "created_at")?;
    let updated_raw = row_string(row, "updated_at")?;
    Ok(McpServerRecord {
        id: row_string(row, "id")?,
        name: row_string(row, "name")?,
        description: row_string(row, "description")?,
        url: row_string(row, "url")?,
        auth_token_encrypted: row_string(row, "auth_token_encrypted")?,
        enabled: i64_to_bool(row.try_get("enabled")?)?,
        timeout_secs,
        tools,
        tools_refreshed_at,
        created_at: parse_timestamp(&created_raw)?,
        updated_at: parse_timestamp(&updated_raw)?,
    })
}

fn row_to_organization(
    row: &AnyRow,
    provider_ids: Vec<String>,
) -> Result<OrganizationRecord, StorageError> {
    let created_raw = row_string(row, "created_at")?;
    let updated_raw = row_string(row, "updated_at")?;
    Ok(OrganizationRecord {
        id: row_string(row, "id")?,
        name: row_string(row, "name")?,
        code: row_string(row, "code")?,
        description: row_string(row, "description")?,
        enabled: i64_to_bool(row.try_get("enabled")?)?,
        api_key_hash: row_string(row, "api_key_hash")?,
        api_key_masked: row_string(row, "api_key_masked")?,
        provider_ids,
        created_at: parse_timestamp(&created_raw)?,
        updated_at: parse_timestamp(&updated_raw)?,
    })
}

fn row_to_user(row: &AnyRow, provider_ids: Vec<String>) -> Result<UserRecord, StorageError> {
    let created_raw = row_string(row, "created_at")?;
    let updated_raw = row_string(row, "updated_at")?;
    Ok(UserRecord {
        id: row_string(row, "id")?,
        name: row_string(row, "name")?,
        email: row_string(row, "email")?,
        phone: row_string(row, "phone")?,
        role: row_string(row, "role")?,
        organization_id: row.try_get("organization_id")?,
        organization_name: row.try_get("organization_name")?,
        enabled: i64_to_bool(row.try_get("enabled")?)?,
        api_key_hash: row_string(row, "api_key_hash")?,
        api_key_masked: row_string(row, "api_key_masked")?,
        provider_ids,
        created_at: parse_timestamp(&created_raw)?,
        updated_at: parse_timestamp(&updated_raw)?,
    })
}

fn row_to_application(
    row: &AnyRow,
    provider_ids: Vec<String>,
) -> Result<ApplicationRecord, StorageError> {
    let created_raw = row_string(row, "created_at")?;
    let updated_raw = row_string(row, "updated_at")?;
    Ok(ApplicationRecord {
        id: row_string(row, "id")?,
        name: row_string(row, "name")?,
        description: row_string(row, "description")?,
        organization_id: row.try_get("organization_id")?,
        organization_name: row.try_get("organization_name")?,
        owner_id: row.try_get("owner_id")?,
        owner_name: row.try_get("owner_name")?,
        enabled: i64_to_bool(row.try_get("enabled")?)?,
        api_key_hash: row_string(row, "api_key_hash")?,
        api_key_masked: row_string(row, "api_key_masked")?,
        provider_ids,
        created_at: parse_timestamp(&created_raw)?,
        updated_at: parse_timestamp(&updated_raw)?,
    })
}

fn map_write_error(error: sqlx::Error) -> StorageError {
    if let sqlx::Error::Database(db_error) = &error
        && db_error.is_unique_violation()
    {
        return StorageError::NameConflict;
    }
    StorageError::Database(error)
}

fn map_directory_write_error(error: sqlx::Error) -> StorageError {
    if let sqlx::Error::Database(db_error) = &error {
        if db_error.is_unique_violation() {
            let constraint = db_error
                .constraint()
                .unwrap_or_default()
                .to_ascii_lowercase();
            let message = db_error.message().to_ascii_lowercase();
            for text in [constraint.as_str(), message.as_str()] {
                if text.contains("email") {
                    return StorageError::Conflict("email");
                }
                if text.contains("code") {
                    return StorageError::Conflict("code");
                }
                if text.contains("name") {
                    return StorageError::Conflict("name");
                }
            }
            return StorageError::Conflict("unique");
        }
        if db_error.is_foreign_key_violation() {
            return StorageError::InvalidReference;
        }
    }
    StorageError::Database(error)
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn store() -> DatabaseStore {
        let store = DatabaseStore::connect("sqlite::memory:").await.unwrap();
        store.migrate().await.unwrap();
        store
    }

    #[test]
    fn database_kind_is_detected_from_url() {
        assert_eq!(
            DatabaseKind::from_url("sqlite://data/gateway.db").unwrap(),
            DatabaseKind::Sqlite
        );
        assert_eq!(
            DatabaseKind::from_url("mysql://user:pass@localhost:3306/gateway").unwrap(),
            DatabaseKind::MySql
        );
        assert_eq!(
            DatabaseKind::from_url("mariadb://localhost/gateway").unwrap(),
            DatabaseKind::MySql
        );
        assert_eq!(
            DatabaseKind::from_url("postgres://localhost/gateway").unwrap(),
            DatabaseKind::Postgres
        );
        assert_eq!(
            DatabaseKind::from_url("postgresql://localhost/gateway").unwrap(),
            DatabaseKind::Postgres
        );
        let error = DatabaseKind::from_url("http://user:secret@localhost/gateway")
            .unwrap_err()
            .to_string();
        assert!(!error.contains("secret"));
        assert!(DatabaseKind::from_url("").is_err());

        assert_eq!(
            DatabaseKind::Postgres.adapt_sql("SELECT a FROM t WHERE b = ? AND c = ?"),
            "SELECT a FROM t WHERE b = $1 AND c = $2"
        );
        assert_eq!(
            DatabaseKind::MySql.adapt_sql("SELECT a FROM t WHERE b = ?"),
            "SELECT a FROM t WHERE b = ?"
        );
    }

    #[tokio::test]
    async fn file_database_is_created_and_migrated() {
        let suffix = format!(
            "gateway-{}-{}",
            std::process::id(),
            Utc::now().timestamp_nanos_opt().unwrap_or_default()
        );
        let directory = Path::new("target").join("test-data").join(&suffix);
        let path = directory.join("gateway.db");
        let database_url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
        let store = DatabaseStore::connect(&database_url).await.unwrap();
        assert_eq!(store.kind(), DatabaseKind::Sqlite);
        store.migrate().await.unwrap();
        assert!(path.exists());
        store
            .create_provider(&new_record("file-1", "File Provider"))
            .await
            .unwrap();
        assert_eq!(store.list_providers().await.unwrap().len(), 1);
        store.pool.close().await;
        drop(store);
        let _ = std::fs::remove_dir_all(&directory);
    }

    fn new_record(id: &str, name: &str) -> NewProviderRecord {
        NewProviderRecord {
            id: id.to_owned(),
            name: name.to_owned(),
            kind: ProviderKind::OpenAiCompatible,
            base_url: "https://api.example.com/v1".to_owned(),
            api_key_encrypted: "v1.ciphertext".to_owned(),
            models: vec!["demo-model".to_owned(), "demo-mini".to_owned()],
            enabled: true,
            timeout_secs: 60,
        }
    }

    #[tokio::test]
    async fn create_list_get_update_delete_round_trip() {
        let store = store().await;
        assert!(store.list_providers().await.unwrap().is_empty());

        let created = store
            .create_provider(&new_record("p1", "Demo Provider"))
            .await
            .unwrap();
        assert_eq!(created.id, "p1");
        assert_eq!(created.kind, ProviderKind::OpenAiCompatible);
        assert_eq!(created.models, vec!["demo-model", "demo-mini"]);
        assert!(created.enabled);

        let listed = store.list_providers().await.unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "Demo Provider");

        let updated = store
            .update_provider(
                "p1",
                &UpdateProviderRecord {
                    name: "Renamed".to_owned(),
                    kind: ProviderKind::Anthropic,
                    base_url: "https://api.anthropic.com".to_owned(),
                    api_key_encrypted: "v1.new-ciphertext".to_owned(),
                    models: vec!["claude-demo".to_owned()],
                    enabled: false,
                    timeout_secs: 120,
                },
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(updated.name, "Renamed");
        assert_eq!(updated.kind, ProviderKind::Anthropic);
        assert!(!updated.enabled);
        assert_eq!(updated.timeout_secs, 120);
        assert_eq!(updated.models, vec!["claude-demo"]);

        assert!(store.delete_provider("p1").await.unwrap());
        assert!(!store.delete_provider("p1").await.unwrap());
        assert!(store.get_provider("p1").await.unwrap().is_none());
        assert!(
            store
                .update_provider(
                    "p1",
                    &UpdateProviderRecord {
                        name: "x".to_owned(),
                        kind: ProviderKind::OpenAi,
                        base_url: "https://api.example.com/v1".to_owned(),
                        api_key_encrypted: "v1.x".to_owned(),
                        models: vec![],
                        enabled: true,
                        timeout_secs: 30,
                    }
                )
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn duplicate_names_are_rejected_case_insensitively() {
        let store = store().await;
        store
            .create_provider(&new_record("p1", "My Provider"))
            .await
            .unwrap();
        let error = store
            .create_provider(&new_record("p2", "my provider"))
            .await
            .unwrap_err();
        assert!(matches!(error, StorageError::NameConflict));

        store
            .create_provider(&new_record("p3", "Other Provider"))
            .await
            .unwrap();
        let error = store
            .update_provider(
                "p3",
                &UpdateProviderRecord {
                    name: "MY PROVIDER".to_owned(),
                    kind: ProviderKind::OpenAiCompatible,
                    base_url: "https://api.example.com/v1".to_owned(),
                    api_key_encrypted: "v1.x".to_owned(),
                    models: vec!["m".to_owned()],
                    enabled: true,
                    timeout_secs: 30,
                },
            )
            .await
            .unwrap_err();
        assert!(matches!(error, StorageError::NameConflict));
    }

    fn new_mcp_record(id: &str, name: &str) -> NewMcpServerRecord {
        NewMcpServerRecord {
            id: id.to_owned(),
            name: name.to_owned(),
            description: "docs server".to_owned(),
            url: "https://mcp.example.com/mcp".to_owned(),
            auth_token_encrypted: "v1.token-ciphertext".to_owned(),
            enabled: true,
            timeout_secs: 30,
        }
    }

    fn demo_tool(name: &str) -> McpTool {
        McpTool {
            name: name.to_owned(),
            title: Some("Demo Tool".to_owned()),
            description: "Does demo things".to_owned(),
            input_schema: serde_json::json!({ "type": "object" }),
            annotations: Some(serde_json::json!({ "readOnlyHint": true })),
        }
    }

    #[tokio::test]
    async fn mcp_server_crud_tools_and_conflicts() {
        let store = store().await;
        assert!(store.list_mcp_servers().await.unwrap().is_empty());

        let created = store
            .create_mcp_server(&new_mcp_record("m1", "docs"))
            .await
            .unwrap();
        assert_eq!(created.name, "docs");
        assert_eq!(created.url, "https://mcp.example.com/mcp");
        assert_eq!(created.timeout_secs, 30);
        assert!(created.enabled);
        assert!(created.tools.is_empty());
        assert_eq!(created.tools_refreshed_at, None);

        let duplicate = store
            .create_mcp_server(&new_mcp_record("m2", "DOCS"))
            .await
            .unwrap_err();
        assert!(matches!(duplicate, StorageError::Conflict("name")));

        let refreshed_at = Utc::now();
        let with_tools = store
            .replace_mcp_server_tools("m1", &[demo_tool("search")], refreshed_at)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(with_tools.tools.len(), 1);
        assert_eq!(with_tools.tools[0].name, "search");
        assert_eq!(
            with_tools.tools[0].annotations,
            Some(serde_json::json!({ "readOnlyHint": true }))
        );
        assert!(with_tools.tools_refreshed_at.is_some());
        assert!(
            store
                .replace_mcp_server_tools("missing", &[], Utc::now())
                .await
                .unwrap()
                .is_none()
        );

        let renamed = store
            .update_mcp_server(
                "m1",
                &UpdateMcpServerRecord {
                    name: "docs-v2".to_owned(),
                    description: "updated".to_owned(),
                    url: "https://mcp.example.com/mcp".to_owned(),
                    auth_token_encrypted: "v1.token-ciphertext".to_owned(),
                    enabled: false,
                    timeout_secs: 45,
                    reset_tools: false,
                },
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(renamed.name, "docs-v2");
        assert!(!renamed.enabled);
        assert_eq!(renamed.timeout_secs, 45);
        assert_eq!(renamed.tools.len(), 1);

        let reset = store
            .update_mcp_server(
                "m1",
                &UpdateMcpServerRecord {
                    name: "docs-v2".to_owned(),
                    description: "updated".to_owned(),
                    url: "https://mcp.example.com/v2/mcp".to_owned(),
                    auth_token_encrypted: "v1.token-ciphertext".to_owned(),
                    enabled: true,
                    timeout_secs: 45,
                    reset_tools: true,
                },
            )
            .await
            .unwrap()
            .unwrap();
        assert!(reset.tools.is_empty());
        assert_eq!(reset.tools_refreshed_at, None);

        let conflict = store
            .create_mcp_server(&new_mcp_record("m3", "other"))
            .await
            .unwrap();
        assert_eq!(conflict.name, "other");
        let update_conflict = store
            .update_mcp_server(
                "m3",
                &UpdateMcpServerRecord {
                    name: "DOCS-V2".to_owned(),
                    description: String::new(),
                    url: "https://mcp.example.com/mcp".to_owned(),
                    auth_token_encrypted: "v1.x".to_owned(),
                    enabled: true,
                    timeout_secs: 30,
                    reset_tools: false,
                },
            )
            .await
            .unwrap_err();
        assert!(matches!(update_conflict, StorageError::Conflict("name")));

        let record = store.get_mcp_server("m1").await.unwrap().unwrap();
        let config = decrypt_mcp_record(record, |ciphertext| {
            assert_eq!(ciphertext, "v1.token-ciphertext");
            Ok("plain-mcp-token".to_owned())
        })
        .unwrap();
        assert_eq!(config.auth_token.expose(), "plain-mcp-token");
        assert_eq!(config.name, "docs-v2");

        let empty_token = McpServerRecord {
            auth_token_encrypted: String::new(),
            ..store.get_mcp_server("m1").await.unwrap().unwrap()
        };
        let config = decrypt_mcp_record(empty_token, |_| {
            panic!("empty token must not invoke decrypt");
        })
        .unwrap();
        assert!(config.auth_token.is_empty());

        let listed = store.list_mcp_servers().await.unwrap();
        assert_eq!(listed.len(), 2);
        assert!(store.delete_mcp_server("m1").await.unwrap());
        assert!(!store.delete_mcp_server("m1").await.unwrap());
        assert!(store.get_mcp_server("m1").await.unwrap().is_none());
    }
}
