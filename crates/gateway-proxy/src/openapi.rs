//! OpenAPI 3.1 document assembled from handler annotations and DTO schemas.

use gateway_core::a2a::{AgentCard, AgentSkill};
use gateway_core::error::{ErrorBody, ErrorEnvelope};
use gateway_core::model::{McpTool, ProviderKind};
use utoipa::OpenApi;

use crate::dto::{
    A2aActionResult, A2aAgentListResponse, A2aAgentResponse, A2aAgentsResponse, A2aErrorResponse,
    A2aHealthResponse, A2aInvokeRequest, A2aInvokeResponse, A2aMetadataResponse,
    A2aRegistryStatusResponse, A2aUrlRequest, ApplicationListResponse, ApplicationResponse,
    CallMcpToolRequest, CreateApplicationRequest, CreateMcpServerRequest,
    CreateOrganizationRequest, CreateProviderRequest, CreateUserRequest, HealthResponse,
    McpServerListResponse, McpServerPublicListResponse, McpServerPublicResponse, McpServerResponse,
    McpServerTestResponse, McpToolCallResponse, McpToolListResponse, McpToolView,
    ModelListResponse, ModelObject, OrganizationListResponse, OrganizationResponse,
    ProviderListResponse, ProviderResponse, ProviderTestResponse, TestMcpServerRequest,
    TestProviderRequest, UpdateApplicationRequest, UpdateMcpServerRequest,
    UpdateOrganizationRequest, UpdateProviderRequest, UpdateUserRequest, UserListResponse,
    UserResponse,
};
use crate::handlers;

/// OpenAPI document for the admin API, data plane and health check.
#[derive(OpenApi)]
#[openapi(
    info(
        title = "AI Gateway API",
        version = "0.1.0",
        description = "Self-hosted OpenAI-compatible AI gateway. `/api/v1/*` is protected by the admin bearer token when GATEWAY_ADMIN_TOKEN is set; `/v1/*` requires an independent API key generated for an organization, user, or application."
    ),
    paths(
        handlers::health::health,
        handlers::providers::list_providers,
        handlers::providers::get_provider,
        handlers::providers::create_provider,
        handlers::providers::update_provider,
        handlers::providers::delete_provider,
        handlers::providers::test_provider,
        handlers::providers::test_provider_draft,
        handlers::organizations::list_organizations,
        handlers::organizations::get_organization,
        handlers::organizations::create_organization,
        handlers::organizations::update_organization,
        handlers::organizations::delete_organization,
        handlers::users::list_users,
        handlers::users::get_user,
        handlers::users::create_user,
        handlers::users::update_user,
        handlers::users::delete_user,
        handlers::applications::list_applications,
        handlers::applications::get_application,
        handlers::applications::create_application,
        handlers::applications::update_application,
        handlers::applications::delete_application,
        handlers::gateway::list_models,
        handlers::gateway::chat_completions,
        handlers::mcp::list_mcp_servers,
        handlers::mcp::get_mcp_server,
        handlers::mcp::create_mcp_server,
        handlers::mcp::update_mcp_server,
        handlers::mcp::delete_mcp_server,
        handlers::mcp::refresh_mcp_server_tools,
        handlers::mcp::test_mcp_server,
        handlers::mcp::call_mcp_server_tool,
        handlers::mcp::test_mcp_server_draft,
        handlers::mcp::list_mcp_tools,
        handlers::mcp::list_public_mcp_servers,
        handlers::mcp::list_public_mcp_tools,
        handlers::mcp::mcp_rpc,
        handlers::a2a::register_agent,
        handlers::a2a::heartbeat_agent,
        handlers::a2a::unregister_agent,
        handlers::a2a::list_registry_agents,
        handlers::a2a::get_registry_agent,
        handlers::a2a::list_a2a_agents_compat,
        handlers::a2a::registry_agent_card,
        handlers::a2a::a2a_health,
        handlers::a2a::a2a_metadata,
        handlers::a2a::list_a2a_agents,
        handlers::a2a::get_a2a_agent,
        handlers::a2a::invoke_a2a_agent,
        handlers::a2a::delete_a2a_agent,
        handlers::a2a::a2a_registry_status
    ),
    components(schemas(
        ProviderKind,
        ProviderResponse,
        ProviderListResponse,
        CreateProviderRequest,
        UpdateProviderRequest,
        TestProviderRequest,
        ProviderTestResponse,
        OrganizationResponse,
        OrganizationListResponse,
        CreateOrganizationRequest,
        UpdateOrganizationRequest,
        UserResponse,
        UserListResponse,
        CreateUserRequest,
        UpdateUserRequest,
        ApplicationResponse,
        ApplicationListResponse,
        CreateApplicationRequest,
        UpdateApplicationRequest,
        McpTool,
        McpServerResponse,
        McpServerListResponse,
        CreateMcpServerRequest,
        UpdateMcpServerRequest,
        TestMcpServerRequest,
        McpServerTestResponse,
        CallMcpToolRequest,
        McpToolCallResponse,
        McpServerPublicResponse,
        McpServerPublicListResponse,
        McpToolView,
        McpToolListResponse,
        AgentCard,
        AgentSkill,
        A2aActionResult,
        A2aErrorResponse,
        A2aUrlRequest,
        A2aAgentsResponse,
        A2aAgentResponse,
        A2aAgentListResponse,
        A2aRegistryStatusResponse,
        A2aInvokeRequest,
        A2aInvokeResponse,
        A2aHealthResponse,
        A2aMetadataResponse,
        ModelObject,
        ModelListResponse,
        HealthResponse,
        ErrorEnvelope,
        ErrorBody
    ))
)]
pub struct ApiDoc;

/// Serialize the OpenAPI document as pretty JSON.
/// This is what `docs/openapi.json` and `/api-docs/openapi.json` are generated from.
pub fn openapi_json() -> String {
    ApiDoc::openapi()
        .to_pretty_json()
        .unwrap_or_else(|_| "{}".to_owned())
}
