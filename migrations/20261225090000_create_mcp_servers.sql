-- Federated MCP (Model Context Protocol) server registry.
-- auth_token_encrypted holds an AES-256-GCM ciphertext (empty when unset).
-- tools_json caches the last successfully discovered tool list.
CREATE TABLE IF NOT EXISTS mcp_servers (
    id                   TEXT PRIMARY KEY NOT NULL,
    name                 TEXT NOT NULL COLLATE NOCASE UNIQUE,
    description          TEXT NOT NULL DEFAULT '',
    url                  TEXT NOT NULL,
    auth_token_encrypted TEXT NOT NULL DEFAULT '',
    enabled              INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    timeout_secs         INTEGER NOT NULL DEFAULT 30 CHECK (timeout_secs > 0),
    tools_json           TEXT NOT NULL DEFAULT '[]',
    tools_refreshed_at   TEXT,
    created_at           TEXT NOT NULL,
    updated_at           TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_mcp_servers_enabled ON mcp_servers (enabled);
