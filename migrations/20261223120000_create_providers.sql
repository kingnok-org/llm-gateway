-- Provider configurations for the AI gateway.
-- API keys are stored as AES-256-GCM ciphertext, never in plaintext.
CREATE TABLE IF NOT EXISTS providers (
    id                TEXT PRIMARY KEY NOT NULL,
    name              TEXT NOT NULL COLLATE NOCASE UNIQUE,
    kind              TEXT NOT NULL,
    base_url          TEXT NOT NULL,
    api_key_encrypted TEXT NOT NULL,
    models            TEXT NOT NULL DEFAULT '[]',
    enabled           INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    timeout_secs      INTEGER NOT NULL DEFAULT 60 CHECK (timeout_secs > 0),
    created_at        TEXT NOT NULL,
    updated_at        TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_providers_enabled ON providers (enabled);
