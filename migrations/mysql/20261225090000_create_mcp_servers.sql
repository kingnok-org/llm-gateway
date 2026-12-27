-- Federated MCP (Model Context Protocol) server registry for MySQL 8+ / MariaDB.
-- auth_token_encrypted holds an AES-256-GCM ciphertext (empty when unset).
-- tools_json caches the last successfully discovered tool list.
CREATE TABLE IF NOT EXISTS mcp_servers (
    id                   VARCHAR(64) PRIMARY KEY NOT NULL,
    name                 VARCHAR(255) NOT NULL,
    description          VARCHAR(1000) NOT NULL,
    url                  VARCHAR(1024) NOT NULL,
    auth_token_encrypted TEXT NOT NULL,
    enabled              BIGINT NOT NULL DEFAULT 1,
    timeout_secs         BIGINT NOT NULL DEFAULT 30,
    tools_json           TEXT NOT NULL,
    tools_refreshed_at   VARCHAR(40) NULL,
    created_at           VARCHAR(40) NOT NULL,
    updated_at           VARCHAR(40) NOT NULL,
    UNIQUE KEY uq_mcp_servers_name (name),
    KEY idx_mcp_servers_enabled (enabled),
    CONSTRAINT chk_mcp_servers_enabled CHECK (enabled IN (0, 1)),
    CONSTRAINT chk_mcp_servers_timeout CHECK (timeout_secs > 0)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
