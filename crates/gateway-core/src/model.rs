//! Core provider and chat domain models.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::ToSchema;

use crate::crypto::SecretString;

/// Supported provider families.
///
/// `kind` selects the wire protocol (via [`ProviderKind::wire_protocol`]) and
/// is also used by the admin UI to group providers and apply defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
pub enum ProviderKind {
    /// OpenAI first-party API.
    #[serde(rename = "openai")]
    OpenAi,
    /// Any OpenAI-compatible `/chat/completions` API (DeepSeek, Qwen, vLLM, ...).
    #[serde(rename = "openai_compatible")]
    OpenAiCompatible,
    /// Anthropic Messages API.
    #[serde(rename = "anthropic")]
    Anthropic,
    /// Google Gemini `generateContent` API.
    #[serde(rename = "gemini")]
    Gemini,
    /// Local Ollama runtime, addressed through its OpenAI-compatible endpoint.
    #[serde(rename = "ollama")]
    Ollama,
}

impl ProviderKind {
    /// Every supported provider kind, in display order.
    pub const ALL: [ProviderKind; 5] = [
        ProviderKind::OpenAi,
        ProviderKind::OpenAiCompatible,
        ProviderKind::Anthropic,
        ProviderKind::Gemini,
        ProviderKind::Ollama,
    ];

    /// Parse a provider kind from its wire representation.
    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == value)
    }

    /// Stable snake_case identifier used in storage, JSON and OpenAPI.
    pub fn as_str(self) -> &'static str {
        match self {
            ProviderKind::OpenAi => "openai",
            ProviderKind::OpenAiCompatible => "openai_compatible",
            ProviderKind::Anthropic => "anthropic",
            ProviderKind::Gemini => "gemini",
            ProviderKind::Ollama => "ollama",
        }
    }

    /// Human readable label for logs.
    pub fn label(self) -> &'static str {
        match self {
            ProviderKind::OpenAi => "OpenAI",
            ProviderKind::OpenAiCompatible => "OpenAI-compatible",
            ProviderKind::Anthropic => "Anthropic",
            ProviderKind::Gemini => "Google Gemini",
            ProviderKind::Ollama => "Ollama",
        }
    }

    /// Wire protocol used to talk to this provider.
    pub fn wire_protocol(self) -> WireProtocol {
        match self {
            ProviderKind::OpenAi | ProviderKind::OpenAiCompatible | ProviderKind::Ollama => {
                WireProtocol::OpenAi
            }
            ProviderKind::Anthropic => WireProtocol::Anthropic,
            ProviderKind::Gemini => WireProtocol::Gemini,
        }
    }

    /// Loopback targets are only allowed for a local Ollama runtime by default.
    pub fn allows_loopback(self) -> bool {
        matches!(self, ProviderKind::Ollama)
    }
}

/// Upstream wire protocol implemented by a provider adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WireProtocol {
    /// OpenAI `/chat/completions` protocol.
    OpenAi,
    /// Anthropic `/v1/messages` protocol.
    Anthropic,
    /// Google Gemini `generateContent` protocol.
    Gemini,
}

/// Decrypted provider configuration used at runtime.
#[derive(Debug, Clone)]
pub struct ProviderConfig {
    /// Stable identifier (UUID string).
    pub id: String,
    /// Display name, unique (case-insensitive).
    pub name: String,
    /// Provider family.
    pub kind: ProviderKind,
    /// Normalized API base URL (no trailing slash).
    pub base_url: String,
    /// Decrypted upstream API key. Never log or serialize this field.
    pub api_key: SecretString,
    /// Models routed to this provider. Exact, case-sensitive match.
    pub models: Vec<String>,
    /// Disabled providers never receive traffic.
    pub enabled: bool,
    /// Per-request upstream timeout in seconds.
    pub timeout_secs: u64,
    /// Creation timestamp.
    pub created_at: DateTime<Utc>,
    /// Last update timestamp.
    pub updated_at: DateTime<Utc>,
}

/// Options for a provider/model selection. Kept small so more routing
/// strategies (weights, fallbacks) can be added without touching adapters.
#[derive(Debug, Clone)]
pub struct ResolvedRoute {
    /// Selected provider.
    pub provider: ProviderConfig,
}

/// Discovered tool metadata for an MCP (Model Context Protocol) server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct McpTool {
    /// Upstream tool name, unique within its MCP server.
    pub name: String,
    /// Optional human-readable title advertised by the server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Tool description shown in the gateway catalog.
    #[serde(default)]
    pub description: String,
    /// JSON Schema describing the tool arguments.
    #[serde(default = "default_tool_input_schema")]
    pub input_schema: Value,
    /// Optional upstream annotations (read-only / destructive hints, ...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub annotations: Option<Value>,
}

/// Default JSON Schema used when an MCP server omits `inputSchema`.
pub fn default_tool_input_schema() -> Value {
    serde_json::json!({ "type": "object" })
}

/// Decrypted MCP server configuration used at runtime.
#[derive(Debug, Clone)]
pub struct McpServerConfig {
    /// Stable identifier (UUID string).
    pub id: String,
    /// Technical name, unique case-insensitively. Used as the tool name prefix.
    pub name: String,
    /// Normalized MCP Streamable HTTP endpoint URL.
    pub url: String,
    /// Optional human-readable description.
    pub description: String,
    /// Decrypted upstream bearer token. Empty when the server needs no auth.
    pub auth_token: SecretString,
    /// Disabled servers are hidden from the data-plane catalog and unified MCP endpoint.
    pub enabled: bool,
    /// Per-request upstream timeout in seconds.
    pub timeout_secs: u64,
    /// Last successfully discovered tool list (may be empty).
    pub tools: Vec<McpTool>,
    /// When tools were last discovered from the upstream server.
    pub tools_refreshed_at: Option<DateTime<Utc>>,
    /// Creation timestamp.
    pub created_at: DateTime<Utc>,
    /// Last update timestamp.
    pub updated_at: DateTime<Utc>,
}

/// Normalized chat completion request handed to a provider adapter.
#[derive(Debug, Clone)]
pub struct ChatRequest {
    /// Model name requested by the client (echoed back in responses).
    pub requested_model: String,
    /// Model name sent to the upstream API.
    pub upstream_model: String,
    /// Whether the client asked for an SSE stream.
    pub stream: bool,
    /// Original OpenAI-style JSON body.
    pub body: Value,
}
