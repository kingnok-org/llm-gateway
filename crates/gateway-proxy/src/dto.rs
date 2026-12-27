//! Request and response DTOs. These types are the source of the OpenAPI
//! document consumed by the frontend type generator.

use gateway_core::a2a::AgentCard;
use gateway_core::model::{McpTool, ProviderKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::ToSchema;

/// Provider resource returned by the admin API. The upstream API key is only
/// exposed as a masked hint.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ProviderResponse {
    /// Stable provider identifier.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Provider family / protocol preset.
    pub kind: ProviderKind,
    /// Normalized upstream base URL.
    pub base_url: String,
    /// Model names routed to this provider.
    pub models: Vec<String>,
    /// Whether traffic may be routed here.
    pub enabled: bool,
    /// Per-request upstream timeout in seconds.
    pub timeout_secs: u64,
    /// Masked API key hint, or `null` when no key is configured.
    pub api_key_masked: Option<String>,
    /// Creation timestamp (RFC 3339).
    pub created_at: String,
    /// Last update timestamp (RFC 3339).
    pub updated_at: String,
}

/// Paged list of providers.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ProviderListResponse {
    /// Providers ordered newest first.
    pub items: Vec<ProviderResponse>,
    /// Total number of configured providers.
    pub total: usize,
}

/// Payload for creating a provider.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreateProviderRequest {
    /// Display name, unique (case-insensitive).
    pub name: String,
    /// Provider family / protocol preset.
    pub kind: ProviderKind,
    /// Upstream API base URL, e.g. `https://api.deepseek.com/v1`.
    pub base_url: String,
    /// Upstream API key. Stored AES-256-GCM encrypted; may be empty for local runtimes.
    #[serde(default)]
    pub api_key: Option<String>,
    /// Model names routed to this provider. At least one is required.
    #[serde(default)]
    pub models: Vec<String>,
    /// Whether the provider can receive traffic. Defaults to `true`.
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    /// Per-request upstream timeout (1-600 seconds). Defaults to 60.
    #[serde(default = "default_timeout")]
    pub timeout_secs: u64,
}

/// Payload for updating a provider (full replacement of mutable fields).
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct UpdateProviderRequest {
    /// Display name, unique (case-insensitive).
    pub name: String,
    /// Provider family / protocol preset.
    pub kind: ProviderKind,
    /// Upstream API base URL.
    pub base_url: String,
    /// New upstream API key. Omit or send an empty string to keep the stored key.
    #[serde(default)]
    pub api_key: Option<String>,
    /// Model names routed to this provider. At least one is required.
    #[serde(default)]
    pub models: Vec<String>,
    /// Whether the provider can receive traffic.
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    /// Per-request upstream timeout (1-600 seconds).
    #[serde(default = "default_timeout")]
    pub timeout_secs: u64,
}

/// Payload for testing an unsaved provider configuration.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct TestProviderRequest {
    /// Provider family / protocol preset.
    pub kind: ProviderKind,
    /// Upstream API base URL.
    pub base_url: String,
    /// Upstream API key to test. Omit or send an empty string for local runtimes.
    #[serde(default)]
    pub api_key: Option<String>,
    /// Existing provider id whose stored API key is reused when `api_key` is omitted or empty.
    #[serde(default)]
    pub provider_id: Option<String>,
    /// Per-request upstream timeout (1-600 seconds). Defaults to 60.
    #[serde(default = "default_timeout")]
    pub timeout_secs: u64,
}

/// Result of a lightweight upstream connectivity test.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ProviderTestResponse {
    /// Whether the upstream responded successfully.
    pub ok: bool,
    /// Round-trip latency in milliseconds.
    pub latency_ms: u64,
    /// Number of models reported by the upstream, when available.
    pub model_count: Option<usize>,
    /// Model names reported by the upstream, when available.
    #[serde(default)]
    pub models: Vec<String>,
    /// Sanitized, human-readable result message.
    pub message: String,
}

/// Organization resource returned by the admin directory API.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct OrganizationResponse {
    /// Stable organization identifier.
    pub id: String,
    /// Display name, unique case-insensitively.
    pub name: String,
    /// Short organization code, unique case-insensitively.
    pub code: String,
    /// Optional description.
    pub description: String,
    /// Whether the organization is active.
    pub enabled: bool,
    /// Hash-masked hint of the generated gateway API key.
    pub api_key_masked: String,
    /// Plaintext generated gateway API key. Present only in the create response.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    /// Associated provider identifiers.
    pub provider_ids: Vec<String>,
    /// Creation timestamp (RFC 3339).
    pub created_at: String,
    /// Last update timestamp (RFC 3339).
    pub updated_at: String,
}

/// List of organizations.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct OrganizationListResponse {
    /// Organizations ordered newest first.
    pub items: Vec<OrganizationResponse>,
    /// Total number of organizations.
    pub total: usize,
}

/// Payload for creating an organization.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreateOrganizationRequest {
    /// Organization name, unique case-insensitively.
    pub name: String,
    /// Short code (letters, digits, `-` and `_`), unique case-insensitively.
    pub code: String,
    /// Optional description.
    #[serde(default)]
    pub description: String,
    /// Whether the organization is active. Defaults to `true`.
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    /// Associated provider ids. At least one is required.
    #[serde(default)]
    pub provider_ids: Vec<String>,
}

/// Payload for updating an organization (full replacement of mutable fields).
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct UpdateOrganizationRequest {
    /// Organization name.
    pub name: String,
    /// Short code.
    pub code: String,
    /// Optional description.
    #[serde(default)]
    pub description: String,
    /// Whether the organization is active.
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    /// Associated provider ids. At least one is required.
    #[serde(default)]
    pub provider_ids: Vec<String>,
}

/// User (personnel) resource returned by the admin directory API.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct UserResponse {
    /// Stable user identifier.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Email address, unique case-insensitively.
    pub email: String,
    /// Phone number.
    pub phone: String,
    /// Role label.
    pub role: String,
    /// Assigned organization id, or `null` when unassigned.
    pub organization_id: Option<String>,
    /// Assigned organization display name, or `null` when unassigned.
    pub organization_name: Option<String>,
    /// Whether the user is active.
    pub enabled: bool,
    /// Masked hint of the generated gateway API key.
    pub api_key_masked: String,
    /// Plaintext generated gateway API key. Present only in the create response.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    /// Associated provider identifiers.
    pub provider_ids: Vec<String>,
    /// Creation timestamp (RFC 3339).
    pub created_at: String,
    /// Last update timestamp (RFC 3339).
    pub updated_at: String,
}

/// List of users.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct UserListResponse {
    /// Users ordered newest first.
    pub items: Vec<UserResponse>,
    /// Total number of users.
    pub total: usize,
}

/// Payload for creating a user.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreateUserRequest {
    /// Display name.
    pub name: String,
    /// Email address, unique case-insensitively.
    pub email: String,
    /// Optional phone number.
    #[serde(default)]
    pub phone: String,
    /// Role label. Defaults to `成员`.
    #[serde(default = "default_role")]
    pub role: String,
    /// Optional organization membership.
    #[serde(default)]
    pub organization_id: Option<String>,
    /// Whether the user is active. Defaults to `true`.
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    /// Associated provider ids. At least one is required.
    #[serde(default)]
    pub provider_ids: Vec<String>,
}

/// Payload for updating a user (full replacement of mutable fields).
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct UpdateUserRequest {
    /// Display name.
    pub name: String,
    /// Email address.
    pub email: String,
    /// Optional phone number.
    #[serde(default)]
    pub phone: String,
    /// Role label.
    #[serde(default = "default_role")]
    pub role: String,
    /// Optional organization membership.
    #[serde(default)]
    pub organization_id: Option<String>,
    /// Whether the user is active.
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    /// Associated provider ids. At least one is required.
    #[serde(default)]
    pub provider_ids: Vec<String>,
}

/// Application resource returned by the admin directory API.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ApplicationResponse {
    /// Stable application identifier.
    pub id: String,
    /// Display name, unique case-insensitively.
    pub name: String,
    /// Optional description.
    pub description: String,
    /// Owning organization id, or `null` when unassigned.
    pub organization_id: Option<String>,
    /// Owning organization display name, or `null` when unassigned.
    pub organization_name: Option<String>,
    /// Owner user id, or `null` when unassigned.
    pub owner_id: Option<String>,
    /// Owner display name, or `null` when unassigned.
    pub owner_name: Option<String>,
    /// Whether the application is active.
    pub enabled: bool,
    /// Masked hint of the generated gateway API key.
    pub api_key_masked: String,
    /// Plaintext generated gateway API key. Present only in the create response.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    /// Associated provider identifiers.
    pub provider_ids: Vec<String>,
    /// Creation timestamp (RFC 3339).
    pub created_at: String,
    /// Last update timestamp (RFC 3339).
    pub updated_at: String,
}

/// List of applications.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ApplicationListResponse {
    /// Applications ordered newest first.
    pub items: Vec<ApplicationResponse>,
    /// Total number of applications.
    pub total: usize,
}

/// Payload for creating an application.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreateApplicationRequest {
    /// Application name, unique case-insensitively.
    pub name: String,
    /// Optional description.
    #[serde(default)]
    pub description: String,
    /// Optional owning organization id.
    #[serde(default)]
    pub organization_id: Option<String>,
    /// Optional owner user id.
    #[serde(default)]
    pub owner_id: Option<String>,
    /// Whether the application is active. Defaults to `true`.
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    /// Associated provider ids. At least one is required.
    #[serde(default)]
    pub provider_ids: Vec<String>,
}

/// Payload for updating an application (full replacement of mutable fields).
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct UpdateApplicationRequest {
    /// Application name.
    pub name: String,
    /// Optional description.
    #[serde(default)]
    pub description: String,
    /// Optional owning organization id.
    #[serde(default)]
    pub organization_id: Option<String>,
    /// Optional owner user id.
    #[serde(default)]
    pub owner_id: Option<String>,
    /// Whether the application is active.
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    /// Associated provider ids. At least one is required.
    #[serde(default)]
    pub provider_ids: Vec<String>,
}

/// MCP (Model Context Protocol) server registered with the gateway.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct McpServerResponse {
    /// Stable MCP server identifier.
    pub id: String,
    /// Technical name (lowercase slug) used as the tool namespace prefix.
    pub name: String,
    /// Optional human-readable description.
    pub description: String,
    /// Normalized MCP Streamable HTTP endpoint URL.
    pub url: String,
    /// Whether the server is exposed on the data plane.
    pub enabled: bool,
    /// Per-request upstream timeout in seconds.
    pub timeout_secs: u64,
    /// Masked hint of the configured bearer token, or `null` when unset.
    pub auth_token_masked: Option<String>,
    /// Last successfully discovered tools.
    pub tools: Vec<McpTool>,
    /// When tools were last discovered from the upstream server.
    pub tools_refreshed_at: Option<String>,
    /// Creation timestamp (RFC 3339).
    pub created_at: String,
    /// Last update timestamp (RFC 3339).
    pub updated_at: String,
}

/// List of registered MCP servers.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct McpServerListResponse {
    /// MCP servers ordered newest first.
    pub items: Vec<McpServerResponse>,
    /// Total number of registered MCP servers.
    pub total: usize,
}

/// Payload for registering an MCP server.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreateMcpServerRequest {
    /// Technical name (lowercase letters, digits and `-`), unique case-insensitively.
    pub name: String,
    /// Optional description.
    #[serde(default)]
    pub description: String,
    /// MCP Streamable HTTP endpoint URL (http/https only).
    pub url: String,
    /// Optional upstream bearer token. Stored AES-256-GCM encrypted.
    #[serde(default)]
    pub auth_token: Option<String>,
    /// Whether the server is exposed on the data plane. Defaults to `true`.
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    /// Per-request upstream timeout (1-600 seconds). Defaults to 30.
    #[serde(default = "default_mcp_timeout")]
    pub timeout_secs: u64,
}

/// Payload for updating an MCP server (full replacement of mutable fields).
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct UpdateMcpServerRequest {
    /// Technical name (lowercase letters, digits and `-`).
    pub name: String,
    /// Optional description.
    #[serde(default)]
    pub description: String,
    /// MCP Streamable HTTP endpoint URL (http/https only).
    pub url: String,
    /// New upstream bearer token. Omit or send an empty string to keep the stored token.
    #[serde(default)]
    pub auth_token: Option<String>,
    /// Whether the server is exposed on the data plane.
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    /// Per-request upstream timeout (1-600 seconds).
    #[serde(default = "default_mcp_timeout")]
    pub timeout_secs: u64,
}

/// Payload for testing an unsaved MCP server configuration.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct TestMcpServerRequest {
    /// MCP Streamable HTTP endpoint URL (http/https only).
    pub url: String,
    /// Bearer token to test. Omit or send an empty string to reuse the stored token.
    #[serde(default)]
    pub auth_token: Option<String>,
    /// Existing MCP server id whose stored token is reused when `auth_token` is omitted or empty.
    #[serde(default)]
    pub mcp_server_id: Option<String>,
    /// Per-request upstream timeout (1-600 seconds). Defaults to 30.
    #[serde(default = "default_mcp_timeout")]
    pub timeout_secs: u64,
}

/// Result of testing connectivity to an MCP server.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct McpServerTestResponse {
    /// Whether the upstream MCP handshake and tool discovery succeeded.
    pub ok: bool,
    /// Round-trip latency in milliseconds.
    pub latency_ms: u64,
    /// Number of tools reported by the upstream MCP server.
    pub tool_count: usize,
    /// Tool metadata reported by the upstream MCP server.
    pub tools: Vec<McpTool>,
    /// Sanitized, human-readable result message.
    pub message: String,
}

/// Payload for test-calling a tool on a registered MCP server.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CallMcpToolRequest {
    /// Tool name advertised by the upstream MCP server (not namespaced).
    pub name: String,
    /// JSON object with tool arguments. Omitted or null means `{}`.
    #[serde(default)]
    pub arguments: Option<Value>,
}

/// Result of test-calling a tool on a registered MCP server.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct McpToolCallResponse {
    /// Whether the upstream tool call completed and returned a JSON-RPC result.
    pub ok: bool,
    /// Round-trip latency in milliseconds (including the MCP handshake).
    pub latency_ms: u64,
    /// MCP `tools/call` result object when `ok` is true.
    pub result: Option<Value>,
    /// Sanitized, human-readable result message.
    pub message: String,
}

/// MCP server visible to data-plane callers (no endpoint URL or credentials).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct McpServerPublicResponse {
    /// Stable MCP server identifier.
    pub id: String,
    /// Technical name used as the tool namespace prefix.
    pub name: String,
    /// Optional human-readable description.
    pub description: String,
    /// Number of discovered tools exposed by this server.
    pub tool_count: usize,
    /// When tools were last discovered from the upstream server.
    pub tools_refreshed_at: Option<String>,
    /// Creation timestamp (RFC 3339).
    pub created_at: String,
    /// Last update timestamp (RFC 3339).
    pub updated_at: String,
}

/// List of enabled MCP servers visible on the data plane.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct McpServerPublicListResponse {
    /// Enabled MCP servers ordered newest first.
    pub items: Vec<McpServerPublicResponse>,
    /// Total number of enabled MCP servers.
    pub total: usize,
}

/// A discovered MCP tool, namespaced under its owning MCP server.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct McpToolView {
    /// Owning MCP server identifier.
    pub server_id: String,
    /// Owning MCP server technical name.
    pub server_name: String,
    /// Tool name advertised by the upstream MCP server.
    pub name: String,
    /// Namespaced tool name exposed by the gateway (`{server_name}__{name}`).
    pub exposed_name: String,
    /// Optional human-readable title advertised by the tool.
    pub title: Option<String>,
    /// Tool description.
    pub description: String,
    /// JSON Schema describing the tool arguments.
    pub input_schema: Value,
    /// Optional upstream annotations (read-only / destructive hints, ...).
    pub annotations: Option<Value>,
}

/// List of discovered MCP tools.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct McpToolListResponse {
    /// Tools ordered by server creation order (newest first) then discovery order.
    pub items: Vec<McpToolView>,
    /// Total number of discovered tools.
    pub total: usize,
}

/// Minimal `{ success, error? }` result used by public A2A registry actions.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct A2aActionResult {
    /// Whether the requested action succeeded.
    pub success: bool,
    /// Sanitized error description when `success` is `false`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Public A2A registry error body.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct A2aErrorResponse {
    /// Sanitized error description.
    pub error: String,
}

/// Payload identifying a registered A2A agent by its endpoint URL.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct A2aUrlRequest {
    /// Agent endpoint URL previously submitted to `/registry/register`.
    #[serde(default)]
    pub url: String,
}

/// Google A2A demo-compatible agent list envelope (`/a2a/agents`).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct A2aAgentsResponse {
    /// Registered agent cards.
    pub agents: Vec<AgentCard>,
}

/// Runtime view of one registered A2A agent.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct A2aAgentResponse {
    /// Latest agent card submitted by the external agent.
    pub card: AgentCard,
    /// When the agent URL was first registered (RFC 3339).
    pub registered_at: String,
    /// When the agent last registered or sent a heartbeat (RFC 3339).
    pub last_seen: String,
    /// Whole seconds elapsed since `last_seen`.
    pub last_seen_secs_ago: u64,
    /// Seconds remaining before the agent is considered stale.
    pub expires_in_secs: u64,
    /// Whether the agent renewed within the configured TTL window.
    pub online: bool,
}

/// Paged list of registered A2A agents.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct A2aAgentListResponse {
    /// Registered agents ordered by most recent heartbeat.
    pub items: Vec<A2aAgentResponse>,
    /// Total number of registered agents.
    pub total: usize,
    /// Agents renewed within the TTL window.
    pub online: usize,
    /// Agents awaiting prune because they exceeded the TTL window.
    pub offline: usize,
}

/// Central A2A registry status and settings shown in the admin UI.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct A2aRegistryStatusResponse {
    /// Central registry display name.
    pub name: String,
    /// Central registry description.
    pub description: String,
    /// Advertised registry base URL.
    pub url: String,
    /// Agent card published by the registry itself.
    pub registry_card: AgentCard,
    /// Seconds without renewal before an agent becomes inactive.
    pub max_age_secs: u64,
    /// Interval in seconds between background prune scans.
    pub prune_interval_secs: u64,
    /// Total registered agents.
    pub total: usize,
    /// Agents renewed within the TTL window.
    pub online: usize,
    /// Agents past the TTL window awaiting pruning.
    pub offline: usize,
}

/// Payload for test-invoking a registered A2A agent with a text message.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct A2aInvokeRequest {
    /// Text message sent to the agent as the user turn.
    pub message: String,
    /// Per-request upstream timeout in seconds (1-600). Defaults to 60.
    #[serde(default)]
    pub timeout_secs: Option<u64>,
}

/// Result of test-invoking a registered A2A agent.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct A2aInvokeResponse {
    /// Whether the agent returned a JSON-RPC result (even if `state` is
    /// `failed`, the raw result is included).
    pub ok: bool,
    /// Round-trip latency in milliseconds.
    pub latency_ms: u64,
    /// Task state reported by the agent (`completed`, `failed`, ...), if any.
    pub state: Option<String>,
    /// Text reply extracted from artifacts or message parts.
    pub reply: Option<String>,
    /// Raw A2A task or message object when `ok` is true.
    pub result: Option<Value>,
    /// Sanitized, human-readable result message.
    pub message: String,
}

/// Health response for the A2A compatibility endpoint.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct A2aHealthResponse {
    /// Always `ok` when the registry is serving.
    pub status: String,
}

/// Metadata advertised by the A2A compatibility endpoint.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct A2aMetadataResponse {
    /// Registry implementation label.
    pub agent_type: String,
    /// Advertised registry capabilities.
    pub capabilities: Vec<String>,
    /// Registry crate version.
    pub version: String,
}

/// OpenAI-compatible model object.
#[derive(Debug, Serialize, ToSchema)]
pub struct ModelObject {
    /// Model id clients pass as `model`.
    pub id: String,
    /// Always `model`.
    pub object: String,
    /// Unix timestamp associated with the provider.
    pub created: i64,
    /// Provider display name.
    pub owned_by: String,
}

/// OpenAI-compatible `/v1/models` response.
#[derive(Debug, Serialize, ToSchema)]
pub struct ModelListResponse {
    /// Always `list`.
    pub object: String,
    /// Available models across enabled providers.
    pub data: Vec<ModelObject>,
}

/// Liveness response.
#[derive(Debug, Serialize, ToSchema)]
pub struct HealthResponse {
    /// Always `ok` when the process is serving.
    pub status: String,
    /// Service name.
    pub name: String,
    /// Crate version.
    pub version: String,
}

fn default_enabled() -> bool {
    true
}

fn default_timeout() -> u64 {
    60
}

fn default_mcp_timeout() -> u64 {
    30
}

fn default_role() -> String {
    "成员".to_owned()
}
