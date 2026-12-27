-- Initial schema for PostgreSQL.
-- API keys are stored as AES-256-GCM ciphertext, never in plaintext.
-- Directory API keys are stored only as a SHA-256 hash plus a masked hint.
CREATE TABLE IF NOT EXISTS providers (
    id                TEXT PRIMARY KEY NOT NULL,
    name              TEXT NOT NULL,
    kind              TEXT NOT NULL,
    base_url          TEXT NOT NULL,
    api_key_encrypted TEXT NOT NULL,
    models            TEXT NOT NULL DEFAULT '[]',
    enabled           BIGINT NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    timeout_secs      BIGINT NOT NULL DEFAULT 60 CHECK (timeout_secs > 0),
    created_at        TEXT NOT NULL,
    updated_at        TEXT NOT NULL
);

CREATE UNIQUE INDEX IF NOT EXISTS uq_providers_name
    ON providers (LOWER(name));
CREATE INDEX IF NOT EXISTS idx_providers_enabled ON providers (enabled);

CREATE TABLE IF NOT EXISTS organizations (
    id             TEXT PRIMARY KEY NOT NULL,
    name           TEXT NOT NULL,
    code           TEXT NOT NULL,
    description    TEXT NOT NULL DEFAULT '',
    enabled        BIGINT NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    api_key_hash   TEXT NOT NULL DEFAULT '',
    api_key_masked TEXT NOT NULL DEFAULT '',
    created_at     TEXT NOT NULL,
    updated_at     TEXT NOT NULL
);

CREATE UNIQUE INDEX IF NOT EXISTS uq_organizations_name
    ON organizations (LOWER(name));
CREATE UNIQUE INDEX IF NOT EXISTS uq_organizations_code
    ON organizations (LOWER(code));
CREATE UNIQUE INDEX IF NOT EXISTS uq_organizations_api_key_hash
    ON organizations (api_key_hash) WHERE api_key_hash <> '';

CREATE TABLE IF NOT EXISTS users (
    id              TEXT PRIMARY KEY NOT NULL,
    name            TEXT NOT NULL,
    email           TEXT NOT NULL,
    phone           TEXT NOT NULL DEFAULT '',
    role            TEXT NOT NULL DEFAULT '成员',
    organization_id TEXT,
    enabled         BIGINT NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    api_key_hash    TEXT NOT NULL DEFAULT '',
    api_key_masked  TEXT NOT NULL DEFAULT '',
    created_at      TEXT NOT NULL,
    updated_at      TEXT NOT NULL,
    FOREIGN KEY (organization_id) REFERENCES organizations (id) ON DELETE SET NULL
);

CREATE UNIQUE INDEX IF NOT EXISTS uq_users_email
    ON users (LOWER(email));
CREATE UNIQUE INDEX IF NOT EXISTS uq_users_api_key_hash
    ON users (api_key_hash) WHERE api_key_hash <> '';
CREATE INDEX IF NOT EXISTS idx_users_organization_id ON users (organization_id);

CREATE TABLE IF NOT EXISTS applications (
    id              TEXT PRIMARY KEY NOT NULL,
    name            TEXT NOT NULL,
    description     TEXT NOT NULL DEFAULT '',
    organization_id TEXT,
    owner_id        TEXT,
    enabled         BIGINT NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    api_key_hash    TEXT NOT NULL DEFAULT '',
    api_key_masked  TEXT NOT NULL DEFAULT '',
    created_at      TEXT NOT NULL,
    updated_at      TEXT NOT NULL,
    FOREIGN KEY (organization_id) REFERENCES organizations (id) ON DELETE SET NULL,
    FOREIGN KEY (owner_id) REFERENCES users (id) ON DELETE SET NULL
);

CREATE UNIQUE INDEX IF NOT EXISTS uq_applications_name
    ON applications (LOWER(name));
CREATE UNIQUE INDEX IF NOT EXISTS uq_applications_api_key_hash
    ON applications (api_key_hash) WHERE api_key_hash <> '';
CREATE INDEX IF NOT EXISTS idx_applications_organization_id ON applications (organization_id);
CREATE INDEX IF NOT EXISTS idx_applications_owner_id ON applications (owner_id);

CREATE TABLE IF NOT EXISTS organization_providers (
    organization_id TEXT NOT NULL,
    provider_id     TEXT NOT NULL,
    PRIMARY KEY (organization_id, provider_id),
    FOREIGN KEY (organization_id) REFERENCES organizations (id) ON DELETE CASCADE,
    FOREIGN KEY (provider_id) REFERENCES providers (id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_organization_providers_provider_id
    ON organization_providers (provider_id);

CREATE TABLE IF NOT EXISTS user_providers (
    user_id     TEXT NOT NULL,
    provider_id TEXT NOT NULL,
    PRIMARY KEY (user_id, provider_id),
    FOREIGN KEY (user_id) REFERENCES users (id) ON DELETE CASCADE,
    FOREIGN KEY (provider_id) REFERENCES providers (id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_user_providers_provider_id ON user_providers (provider_id);

CREATE TABLE IF NOT EXISTS application_providers (
    application_id TEXT NOT NULL,
    provider_id    TEXT NOT NULL,
    PRIMARY KEY (application_id, provider_id),
    FOREIGN KEY (application_id) REFERENCES applications (id) ON DELETE CASCADE,
    FOREIGN KEY (provider_id) REFERENCES providers (id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_application_providers_provider_id
    ON application_providers (provider_id);
