-- Initial schema for MySQL 8+ / MariaDB.
-- API keys are stored as AES-256-GCM ciphertext, never in plaintext.
-- Directory API keys are stored only as a SHA-256 hash plus a masked hint.
CREATE TABLE IF NOT EXISTS providers (
    id                VARCHAR(64) PRIMARY KEY NOT NULL,
    name              VARCHAR(255) NOT NULL,
    kind              VARCHAR(64) NOT NULL,
    base_url          VARCHAR(1024) NOT NULL,
    api_key_encrypted TEXT NOT NULL,
    models            TEXT NOT NULL,
    enabled           BIGINT NOT NULL DEFAULT 1,
    timeout_secs      BIGINT NOT NULL DEFAULT 60,
    created_at        VARCHAR(40) NOT NULL,
    updated_at        VARCHAR(40) NOT NULL,
    UNIQUE KEY uq_providers_name (name),
    KEY idx_providers_enabled (enabled),
    CONSTRAINT chk_providers_enabled CHECK (enabled IN (0, 1)),
    CONSTRAINT chk_providers_timeout CHECK (timeout_secs > 0)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS organizations (
    id             VARCHAR(64) PRIMARY KEY NOT NULL,
    name           VARCHAR(255) NOT NULL,
    code           VARCHAR(128) NOT NULL,
    description    VARCHAR(1000) NOT NULL,
    enabled        BIGINT NOT NULL DEFAULT 1,
    api_key_hash   VARCHAR(64) NOT NULL,
    api_key_masked VARCHAR(128) NOT NULL,
    created_at     VARCHAR(40) NOT NULL,
    updated_at     VARCHAR(40) NOT NULL,
    UNIQUE KEY uq_organizations_name (name),
    UNIQUE KEY uq_organizations_code (code),
    UNIQUE KEY uq_organizations_api_key_hash (api_key_hash),
    CONSTRAINT chk_organizations_enabled CHECK (enabled IN (0, 1))
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS users (
    id              VARCHAR(64) PRIMARY KEY NOT NULL,
    name            VARCHAR(255) NOT NULL,
    email           VARCHAR(320) NOT NULL,
    phone           VARCHAR(64) NOT NULL,
    role            VARCHAR(128) NOT NULL,
    organization_id VARCHAR(64) NULL,
    enabled         BIGINT NOT NULL DEFAULT 1,
    api_key_hash    VARCHAR(64) NOT NULL,
    api_key_masked  VARCHAR(128) NOT NULL,
    created_at      VARCHAR(40) NOT NULL,
    updated_at      VARCHAR(40) NOT NULL,
    UNIQUE KEY uq_users_email (email),
    UNIQUE KEY uq_users_api_key_hash (api_key_hash),
    KEY idx_users_organization_id (organization_id),
    CONSTRAINT fk_users_organization FOREIGN KEY (organization_id)
        REFERENCES organizations (id) ON DELETE SET NULL,
    CONSTRAINT chk_users_enabled CHECK (enabled IN (0, 1))
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS applications (
    id              VARCHAR(64) PRIMARY KEY NOT NULL,
    name            VARCHAR(255) NOT NULL,
    description     VARCHAR(1000) NOT NULL,
    organization_id VARCHAR(64) NULL,
    owner_id        VARCHAR(64) NULL,
    enabled         BIGINT NOT NULL DEFAULT 1,
    api_key_hash    VARCHAR(64) NOT NULL,
    api_key_masked  VARCHAR(128) NOT NULL,
    created_at      VARCHAR(40) NOT NULL,
    updated_at      VARCHAR(40) NOT NULL,
    UNIQUE KEY uq_applications_name (name),
    UNIQUE KEY uq_applications_api_key_hash (api_key_hash),
    KEY idx_applications_organization_id (organization_id),
    KEY idx_applications_owner_id (owner_id),
    CONSTRAINT fk_applications_organization FOREIGN KEY (organization_id)
        REFERENCES organizations (id) ON DELETE SET NULL,
    CONSTRAINT fk_applications_owner FOREIGN KEY (owner_id)
        REFERENCES users (id) ON DELETE SET NULL,
    CONSTRAINT chk_applications_enabled CHECK (enabled IN (0, 1))
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS organization_providers (
    organization_id VARCHAR(64) NOT NULL,
    provider_id     VARCHAR(64) NOT NULL,
    PRIMARY KEY (organization_id, provider_id),
    KEY idx_organization_providers_provider_id (provider_id),
    CONSTRAINT fk_organization_providers_organization FOREIGN KEY (organization_id)
        REFERENCES organizations (id) ON DELETE CASCADE,
    CONSTRAINT fk_organization_providers_provider FOREIGN KEY (provider_id)
        REFERENCES providers (id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS user_providers (
    user_id     VARCHAR(64) NOT NULL,
    provider_id VARCHAR(64) NOT NULL,
    PRIMARY KEY (user_id, provider_id),
    KEY idx_user_providers_provider_id (provider_id),
    CONSTRAINT fk_user_providers_user FOREIGN KEY (user_id)
        REFERENCES users (id) ON DELETE CASCADE,
    CONSTRAINT fk_user_providers_provider FOREIGN KEY (provider_id)
        REFERENCES providers (id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS application_providers (
    application_id VARCHAR(64) NOT NULL,
    provider_id    VARCHAR(64) NOT NULL,
    PRIMARY KEY (application_id, provider_id),
    KEY idx_application_providers_provider_id (provider_id),
    CONSTRAINT fk_application_providers_application FOREIGN KEY (application_id)
        REFERENCES applications (id) ON DELETE CASCADE,
    CONSTRAINT fk_application_providers_provider FOREIGN KEY (provider_id)
        REFERENCES providers (id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
