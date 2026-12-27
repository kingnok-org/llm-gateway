-- Provider associations and generated data-plane API keys for directory
-- resources. Deleting a provider or directory resource removes its links.
ALTER TABLE organizations ADD COLUMN api_key_hash TEXT NOT NULL DEFAULT '';
ALTER TABLE organizations ADD COLUMN api_key_masked TEXT NOT NULL DEFAULT '';

ALTER TABLE users ADD COLUMN api_key_hash TEXT NOT NULL DEFAULT '';
ALTER TABLE users ADD COLUMN api_key_masked TEXT NOT NULL DEFAULT '';

ALTER TABLE applications ADD COLUMN api_key_hash TEXT NOT NULL DEFAULT '';
ALTER TABLE applications ADD COLUMN api_key_masked TEXT NOT NULL DEFAULT '';

CREATE UNIQUE INDEX IF NOT EXISTS idx_organizations_api_key_hash
    ON organizations (api_key_hash) WHERE api_key_hash <> '';
CREATE UNIQUE INDEX IF NOT EXISTS idx_users_api_key_hash
    ON users (api_key_hash) WHERE api_key_hash <> '';
CREATE UNIQUE INDEX IF NOT EXISTS idx_applications_api_key_hash
    ON applications (api_key_hash) WHERE api_key_hash <> '';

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
