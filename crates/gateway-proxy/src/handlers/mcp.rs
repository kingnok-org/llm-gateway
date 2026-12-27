//! Admin CRUD for upstream MCP servers and data-plane MCP catalog /
//! unified Streamable HTTP endpoint.

use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use chrono::Utc;
use gateway_core::crypto::{SecretString, mask_secret};
use gateway_core::error::McpError;
use gateway_core::model::{McpServerConfig, McpTool};
use gateway_core::net::{validate_base_url_shape, validate_resolved_targets_for_mcp};
use gateway_mcp::{MCP_PROTOCOL_VERSION, McpServerContext};
use gateway_storage::{NewMcpServerRecord, UpdateMcpServerRecord};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::dto::{
    CallMcpToolRequest, CreateMcpServerRequest, McpServerListResponse, McpServerPublicListResponse,
    McpServerPublicResponse, McpServerResponse, McpServerTestResponse, McpToolCallResponse,
    McpToolListResponse, McpToolView, TestMcpServerRequest, UpdateMcpServerRequest,
};
use crate::error::{
    ApiError, describe_mcp_call_error_zh, describe_mcp_error_zh, map_json_rejection,
};
use crate::handlers::common::{format_timestamp, validate_description};
use crate::state::{AppState, map_storage_error};

/// Separator between the MCP server technical name and the upstream tool name
/// in the namespaced tool names exposed by the gateway.
pub(crate) const MCP_TOOL_SEPARATOR: &str = "__";

/// Maximum number of tools returned by the unified `tools/list` RPC.
const MAX_UNIFIED_TOOLS: usize = 2000;

/// Optional server filter for tool listings.
#[derive(Debug, Default, Deserialize)]
pub struct McpToolQuery {
    server_id: Option<String>,
}

/// List every registered MCP server (admin view).
#[utoipa::path(
    get,
    path = "/api/v1/mcp/servers",
    tag = "mcp",
    responses(
        (status = 200, description = "MCP server list", body = McpServerListResponse),
        (status = 401, description = "Missing or invalid admin token", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn list_mcp_servers(State(state): State<Arc<AppState>>) -> Json<McpServerListResponse> {
    let configs = state.list_mcp_server_configs().await;
    let items: Vec<McpServerResponse> = configs.iter().map(to_response).collect();
    let total = items.len();
    Json(McpServerListResponse { items, total })
}

/// Fetch a single registered MCP server.
#[utoipa::path(
    get,
    path = "/api/v1/mcp/servers/{id}",
    tag = "mcp",
    params(("id" = String, Path, description = "MCP server id")),
    responses(
        (status = 200, description = "MCP server", body = McpServerResponse),
        (status = 404, description = "MCP server not found", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn get_mcp_server(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<McpServerResponse>, ApiError> {
    let config = state
        .find_mcp_server(&id)
        .await
        .ok_or_else(|| ApiError::not_found("MCP 服务不存在"))?;
    Ok(Json(to_response(&config)))
}

/// Register an MCP server by URL, encrypt its optional bearer token, and
/// attempt an initial tool discovery. Discovery failures do not fail the
/// registration; the cached tool list stays empty until a refresh succeeds.
#[utoipa::path(
    post,
    path = "/api/v1/mcp/servers",
    tag = "mcp",
    request_body = CreateMcpServerRequest,
    responses(
        (status = 201, description = "MCP server registered", body = McpServerResponse),
        (status = 400, description = "Validation error", body = gateway_core::error::ErrorEnvelope),
        (status = 409, description = "Duplicate MCP server name", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn create_mcp_server(
    State(state): State<Arc<AppState>>,
    payload: Result<Json<CreateMcpServerRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<McpServerResponse>), ApiError> {
    let Json(request) = payload.map_err(map_json_rejection)?;
    let name = validate_mcp_name(&request.name)?;
    let description = validate_description(&request.description, "MCP 服务描述")?;
    let timeout_secs = validate_mcp_timeout(request.timeout_secs)?;
    let url = validate_mcp_url(&state, &request.url).await?;
    let auth_token = validate_auth_token(request.auth_token.as_deref())?;
    let auth_token_encrypted = state
        .cipher
        .encrypt(auth_token.expose())
        .map_err(|error| ApiError::internal(format!("failed to encrypt MCP token: {error}")))?;

    let id = Uuid::new_v4().to_string();
    state
        .store
        .create_mcp_server(&NewMcpServerRecord {
            id: id.clone(),
            name,
            description,
            url,
            auth_token_encrypted,
            enabled: request.enabled,
            timeout_secs,
        })
        .await
        .map_err(map_storage_error)?;
    state.reload_mcp_servers().await?;

    if let Some(config) = state.find_mcp_server(&id).await {
        discover_and_store(&state, &config).await;
    }
    state.reload_mcp_servers().await?;

    let config = state
        .find_mcp_server(&id)
        .await
        .ok_or_else(|| ApiError::internal("MCP server missing after creation"))?;
    Ok((StatusCode::CREATED, Json(to_response(&config))))
}

/// Replace an MCP server's mutable fields. Omitting `auth_token` (or sending
/// an empty string) keeps the stored token. Changing the URL or token clears
/// cached tools and re-runs discovery.
#[utoipa::path(
    put,
    path = "/api/v1/mcp/servers/{id}",
    tag = "mcp",
    params(("id" = String, Path, description = "MCP server id")),
    request_body = UpdateMcpServerRequest,
    responses(
        (status = 200, description = "MCP server updated", body = McpServerResponse),
        (status = 400, description = "Validation error", body = gateway_core::error::ErrorEnvelope),
        (status = 404, description = "MCP server not found", body = gateway_core::error::ErrorEnvelope),
        (status = 409, description = "Duplicate MCP server name", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn update_mcp_server(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    payload: Result<Json<UpdateMcpServerRequest>, JsonRejection>,
) -> Result<Json<McpServerResponse>, ApiError> {
    let Json(request) = payload.map_err(map_json_rejection)?;
    let existing = state
        .find_mcp_server(&id)
        .await
        .ok_or_else(|| ApiError::not_found("MCP 服务不存在"))?;
    let name = validate_mcp_name(&request.name)?;
    let description = validate_description(&request.description, "MCP 服务描述")?;
    let timeout_secs = validate_mcp_timeout(request.timeout_secs)?;
    let url = validate_mcp_url(&state, &request.url).await?;

    let new_token = match request.auth_token.as_deref() {
        Some(raw) if !raw.trim().is_empty() => validate_auth_token(Some(raw))?,
        _ => existing.auth_token.clone(),
    };
    let token_changed = new_token.expose() != existing.auth_token.expose();
    let auth_token_encrypted = state
        .cipher
        .encrypt(new_token.expose())
        .map_err(|error| ApiError::internal(format!("failed to encrypt MCP token: {error}")))?;
    let reset_tools = token_changed || url != existing.url;

    state
        .store
        .update_mcp_server(
            &id,
            &UpdateMcpServerRecord {
                name,
                description,
                url,
                auth_token_encrypted,
                enabled: request.enabled,
                timeout_secs,
                reset_tools,
            },
        )
        .await
        .map_err(map_storage_error)?
        .ok_or_else(|| ApiError::not_found("MCP 服务不存在"))?;
    state.reload_mcp_servers().await?;

    if let Some(config) = state.find_mcp_server(&id).await
        && (reset_tools || config.tools.is_empty())
    {
        discover_and_store(&state, &config).await;
        state.reload_mcp_servers().await?;
    }

    let config = state
        .find_mcp_server(&id)
        .await
        .ok_or_else(|| ApiError::internal("MCP server missing after update"))?;
    Ok(Json(to_response(&config)))
}

/// Delete an MCP server registration.
#[utoipa::path(
    delete,
    path = "/api/v1/mcp/servers/{id}",
    tag = "mcp",
    params(("id" = String, Path, description = "MCP server id")),
    responses(
        (status = 204, description = "MCP server deleted"),
        (status = 404, description = "MCP server not found", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn delete_mcp_server(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let deleted = state
        .store
        .delete_mcp_server(&id)
        .await
        .map_err(map_storage_error)?;
    if !deleted {
        return Err(ApiError::not_found("MCP 服务不存在"));
    }
    state.reload_mcp_servers().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Re-discover the upstream MCP server's tools and persist the refreshed list.
#[utoipa::path(
    post,
    path = "/api/v1/mcp/servers/{id}/refresh",
    tag = "mcp",
    params(("id" = String, Path, description = "MCP server id")),
    responses(
        (status = 200, description = "MCP tools refreshed", body = McpServerResponse),
        (status = 404, description = "MCP server not found", body = gateway_core::error::ErrorEnvelope),
        (status = 502, description = "Upstream MCP server failure", body = gateway_core::error::ErrorEnvelope),
        (status = 504, description = "Upstream MCP server timeout", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn refresh_mcp_server_tools(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<McpServerResponse>, ApiError> {
    let config = state
        .find_mcp_server(&id)
        .await
        .ok_or_else(|| ApiError::not_found("MCP 服务不存在"))?;
    let (tools, refreshed_at) = match discover_tools(&state, &config).await {
        Ok(tools) => (tools, Utc::now()),
        Err(error) => {
            tracing::warn!(mcp_server = %config.name, error = %error, "MCP tool refresh failed");
            return Err(ApiError::from(gateway_core::error::AppError::Mcp(error)));
        }
    };
    state
        .store
        .replace_mcp_server_tools(&id, &tools, refreshed_at)
        .await
        .map_err(map_storage_error)?
        .ok_or_else(|| ApiError::not_found("MCP 服务不存在"))?;
    state.reload_mcp_servers().await?;
    let config = state
        .find_mcp_server(&id)
        .await
        .ok_or_else(|| ApiError::internal("MCP server missing after refresh"))?;
    Ok(Json(to_response(&config)))
}

/// Test connectivity to a configured MCP server. Upstream failures return
/// `200` with `ok: false` and a sanitized message.
#[utoipa::path(
    post,
    path = "/api/v1/mcp/servers/{id}/test",
    tag = "mcp",
    params(("id" = String, Path, description = "MCP server id")),
    responses(
        (status = 200, description = "MCP connectivity test result", body = McpServerTestResponse),
        (status = 404, description = "MCP server not found", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn test_mcp_server(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<McpServerTestResponse>, ApiError> {
    let config = state
        .find_mcp_server(&id)
        .await
        .ok_or_else(|| ApiError::not_found("MCP 服务不存在"))?;
    Ok(Json(run_mcp_test(&state, &config).await))
}

/// Test connectivity using unsaved form values before creating or editing an
/// MCP server. When `mcp_server_id` is supplied and no draft token is given,
/// the stored token of that server is reused.
#[utoipa::path(
    post,
    path = "/api/v1/mcp/test",
    tag = "mcp",
    request_body = TestMcpServerRequest,
    responses(
        (status = 200, description = "MCP connectivity test result", body = McpServerTestResponse),
        (status = 400, description = "Validation error", body = gateway_core::error::ErrorEnvelope),
        (status = 404, description = "Referenced MCP server not found", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn test_mcp_server_draft(
    State(state): State<Arc<AppState>>,
    payload: Result<Json<TestMcpServerRequest>, JsonRejection>,
) -> Result<Json<McpServerTestResponse>, ApiError> {
    let Json(request) = payload.map_err(map_json_rejection)?;
    let timeout_secs = validate_mcp_timeout(request.timeout_secs)?;
    let url = validate_mcp_url(&state, &request.url).await?;
    let mut token = validate_auth_token(request.auth_token.as_deref())?;
    if token.is_empty()
        && let Some(server_id) = request
            .mcp_server_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
    {
        let existing = state
            .find_mcp_server(server_id)
            .await
            .ok_or_else(|| ApiError::not_found("MCP 服务不存在"))?;
        token = existing.auth_token;
    }
    let config = McpServerConfig {
        id: "draft".to_owned(),
        name: "draft".to_owned(),
        url,
        description: String::new(),
        auth_token: token,
        enabled: true,
        timeout_secs,
        tools: Vec::new(),
        tools_refreshed_at: None,
        created_at: Utc::now(),
        updated_at: Utc::now(),
    };
    Ok(Json(run_mcp_test(&state, &config).await))
}

/// Test-call a tool on a registered MCP server using its stored endpoint and
/// bearer token. Upstream failures return `200` with `ok: false` and a
/// sanitized message.
#[utoipa::path(
    post,
    path = "/api/v1/mcp/servers/{id}/tools/call",
    tag = "mcp",
    params(("id" = String, Path, description = "MCP server id")),
    request_body = CallMcpToolRequest,
    responses(
        (status = 200, description = "MCP tool test call result", body = McpToolCallResponse),
        (status = 400, description = "Unknown tool or invalid arguments", body = gateway_core::error::ErrorEnvelope),
        (status = 404, description = "MCP server not found", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn call_mcp_server_tool(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    payload: Result<Json<CallMcpToolRequest>, JsonRejection>,
) -> Result<Json<McpToolCallResponse>, ApiError> {
    let Json(request) = payload.map_err(map_json_rejection)?;
    let config = state
        .find_mcp_server(&id)
        .await
        .ok_or_else(|| ApiError::not_found("MCP 服务不存在"))?;
    let name = request.name.trim().to_owned();
    if name.is_empty() {
        return Err(ApiError::validation("MCP 工具名称不能为空"));
    }
    if !config.tools.iter().any(|tool| tool.name == name) {
        return Err(ApiError::validation("MCP 工具不存在或尚未发现"));
    }
    let arguments = match request.arguments {
        None | Some(Value::Null) => json!({}),
        Some(Value::Object(map)) => Value::Object(map),
        Some(_) => return Err(ApiError::validation("工具参数必须是 JSON 对象")),
    };

    let ctx = McpServerContext {
        url: &config.url,
        auth_token: &config.auth_token,
        timeout: Duration::from_secs(config.timeout_secs),
    };
    let started = Instant::now();
    let result = state.mcp_client.call_tool(&ctx, &name, arguments).await;
    let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let response = match result {
        Ok(result) => {
            let is_error = result
                .get("isError")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            McpToolCallResponse {
                ok: true,
                latency_ms,
                result: Some(result),
                message: if is_error {
                    "工具返回了错误结果（isError=true）".to_owned()
                } else {
                    "工具调用成功".to_owned()
                },
            }
        }
        Err(error) => {
            tracing::warn!(
                mcp_server = %config.name,
                tool = %name,
                error = %error,
                "MCP tool test call failed"
            );
            McpToolCallResponse {
                ok: false,
                latency_ms,
                result: None,
                message: describe_mcp_call_error_zh(&error).to_owned(),
            }
        }
    };
    Ok(Json(response))
}

/// List discovered tools across all registered MCP servers (admin view).
#[utoipa::path(
    get,
    path = "/api/v1/mcp/tools",
    tag = "mcp",
    params(("server_id" = Option<String>, Query, description = "Only list tools for this MCP server id")),
    responses(
        (status = 200, description = "MCP tools", body = McpToolListResponse),
        (status = 401, description = "Missing or invalid admin token", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn list_mcp_tools(
    State(state): State<Arc<AppState>>,
    Query(query): Query<McpToolQuery>,
) -> Json<McpToolListResponse> {
    let configs = state.list_mcp_server_configs().await;
    let server_filter = query
        .server_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let mut items = Vec::new();
    for server in &configs {
        if server_filter.is_some_and(|id| id != server.id) {
            continue;
        }
        items.extend(server.tools.iter().map(|tool| tool_view(server, tool)));
    }
    let total = items.len();
    Json(McpToolListResponse { items, total })
}

/// List enabled MCP servers visible on the data plane. Requires a valid
/// gateway API key; endpoint URLs and tokens are never returned.
#[utoipa::path(
    get,
    path = "/v1/mcp/servers",
    tag = "mcp",
    responses(
        (status = 200, description = "Enabled MCP servers", body = McpServerPublicListResponse),
        (status = 401, description = "Missing or invalid gateway API key", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn list_public_mcp_servers(
    State(state): State<Arc<AppState>>,
) -> Json<McpServerPublicListResponse> {
    let configs = state.list_mcp_server_configs().await;
    let items: Vec<McpServerPublicResponse> = configs
        .iter()
        .filter(|server| server.enabled)
        .map(|server| McpServerPublicResponse {
            id: server.id.clone(),
            name: server.name.clone(),
            description: server.description.clone(),
            tool_count: server.tools.len(),
            tools_refreshed_at: server.tools_refreshed_at.map(format_timestamp),
            created_at: format_timestamp(server.created_at),
            updated_at: format_timestamp(server.updated_at),
        })
        .collect();
    let total = items.len();
    Json(McpServerPublicListResponse { items, total })
}

/// List discovered MCP tools exposed by enabled MCP servers.
#[utoipa::path(
    get,
    path = "/v1/mcp/tools",
    tag = "mcp",
    params(("server_id" = Option<String>, Query, description = "Only list tools for this MCP server id")),
    responses(
        (status = 200, description = "Enabled MCP tools", body = McpToolListResponse),
        (status = 401, description = "Missing or invalid gateway API key", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn list_public_mcp_tools(
    State(state): State<Arc<AppState>>,
    Query(query): Query<McpToolQuery>,
) -> Json<McpToolListResponse> {
    let configs = state.list_mcp_server_configs().await;
    let server_filter = query
        .server_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let mut items = Vec::new();
    for server in configs.iter().filter(|server| server.enabled) {
        if server_filter.is_some_and(|id| id != server.id) {
            continue;
        }
        items.extend(server.tools.iter().map(|tool| tool_view(server, tool)));
    }
    let total = items.len();
    Json(McpToolListResponse { items, total })
}

/// Unified MCP Streamable HTTP endpoint (JSON-RPC 2.0 over HTTP POST).
///
/// Supports the stateless subset needed to consume registered MCP servers:
/// `initialize`, notifications, `ping`, `tools/list` (aggregated and
/// namespaced as `{server_name}__{tool_name}`) and `tools/call` (routed to the
/// owning enabled upstream server). Requires a valid gateway API key.
#[utoipa::path(
    post,
    path = "/v1/mcp",
    tag = "mcp",
    request_body(
        content = Value,
        description = "JSON-RPC 2.0 MCP request",
        example = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/list",
            "params": {}
        })
    ),
    responses(
        (status = 200, description = "JSON-RPC 2.0 response", body = Value),
        (status = 202, description = "Notification accepted (no body)"),
        (status = 400, description = "Invalid JSON-RPC request", body = Value),
        (status = 401, description = "Missing or invalid gateway API key", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn mcp_rpc(
    State(state): State<Arc<AppState>>,
    payload: Result<Json<Value>, JsonRejection>,
) -> Response {
    let Json(body) = match payload {
        Ok(payload) => payload,
        Err(rejection) => {
            if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
                return ApiError::from(gateway_core::error::AppError::PayloadTooLarge(
                    "Request body is too large.".to_owned(),
                ))
                .into_response();
            }
            tracing::debug!(detail = %rejection.body_text(), "rejected invalid MCP JSON-RPC body");
            return json_rpc_http_error(
                StatusCode::BAD_REQUEST,
                rpc_error(Value::Null, -32700, "Parse error"),
            );
        }
    };

    let object = match body.as_object() {
        Some(object) => object,
        None => {
            return json_rpc_http_error(
                StatusCode::BAD_REQUEST,
                rpc_error(Value::Null, -32600, "Invalid Request"),
            );
        }
    };
    let id = object.get("id").cloned();
    let Some(id) = id else {
        // Notifications (e.g. notifications/initialized) expect 202 and no body.
        return StatusCode::ACCEPTED.into_response();
    };
    if !matches!(id, Value::String(_) | Value::Number(_) | Value::Null) {
        return json_rpc_http_error(
            StatusCode::BAD_REQUEST,
            rpc_error(Value::Null, -32600, "Invalid Request"),
        );
    }
    if object.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return json_rpc_http_error(
            StatusCode::BAD_REQUEST,
            rpc_error(id, -32600, "Invalid Request"),
        );
    }
    let Some(method) = object.get("method").and_then(Value::as_str) else {
        return json_rpc_http_error(
            StatusCode::BAD_REQUEST,
            rpc_error(id, -32600, "Invalid Request"),
        );
    };
    let params = object.get("params").cloned().unwrap_or(Value::Null);

    let response = match method {
        "initialize" => rpc_ok(
            id,
            json!({
                "protocolVersion": MCP_PROTOCOL_VERSION,
                "capabilities": {
                    "tools": { "listChanged": false }
                },
                "serverInfo": {
                    "name": "ai-gateway",
                    "version": env!("CARGO_PKG_VERSION")
                },
                "instructions": "MCP tools from registered upstream servers. Tool names are namespaced as server__tool."
            }),
        ),
        "ping" => rpc_ok(id, json!({})),
        "tools/list" => {
            let configs = state.list_mcp_server_configs().await;
            let mut tools = Vec::new();
            for server in configs.iter().filter(|server| server.enabled) {
                for tool in &server.tools {
                    if tools.len() >= MAX_UNIFIED_TOOLS {
                        break;
                    }
                    let mut entry = json!({
                        "name": exposed_tool_name(&server.name, &tool.name),
                        "description": tool.description,
                        "inputSchema": tool.input_schema,
                    });
                    if let Some(title) = &tool.title {
                        entry["title"] = Value::String(title.clone());
                    }
                    if let Some(annotations) = &tool.annotations {
                        entry["annotations"] = annotations.clone();
                    }
                    tools.push(entry);
                }
            }
            rpc_ok(id, json!({ "tools": tools }))
        }
        "tools/call" => handle_rpc_tool_call(&state, id, params).await,
        _ => rpc_error(id, -32601, "Method not found"),
    };
    json_rpc_http_error(StatusCode::OK, response)
}

async fn handle_rpc_tool_call(state: &AppState, id: Value, params: Value) -> Value {
    let Some(params) = params.as_object() else {
        return rpc_error(id, -32602, "Invalid params");
    };
    let Some(exposed_name) = params.get("name").and_then(Value::as_str).map(str::trim) else {
        return rpc_error(id, -32602, "Invalid params");
    };
    let Some((server_name, tool_name)) = exposed_name.split_once(MCP_TOOL_SEPARATOR) else {
        return rpc_error(id, -32602, "Unknown tool");
    };
    if server_name.is_empty() || tool_name.is_empty() {
        return rpc_error(id, -32602, "Unknown tool");
    }
    let arguments = match params.get("arguments") {
        None | Some(Value::Null) => json!({}),
        Some(Value::Object(map)) => Value::Object(map.clone()),
        Some(_) => return rpc_error(id, -32602, "Invalid params"),
    };

    let servers = state.list_mcp_server_configs().await;
    let Some(server) = servers
        .iter()
        .find(|server| server.enabled && server.name == server_name)
    else {
        return rpc_error(id, -32602, "Unknown tool");
    };
    if !server.tools.iter().any(|tool| tool.name == tool_name) {
        return rpc_error(id, -32602, "Unknown tool");
    }

    let ctx = McpServerContext {
        url: &server.url,
        auth_token: &server.auth_token,
        timeout: Duration::from_secs(server.timeout_secs),
    };
    match state.mcp_client.call_tool(&ctx, tool_name, arguments).await {
        Ok(result) => rpc_ok(id, result),
        Err(error) => {
            tracing::warn!(
                mcp_server = %server.name,
                tool = %tool_name,
                error = %error,
                "upstream MCP tool call failed"
            );
            rpc_error(id, -32603, rpc_upstream_error_message(&error))
        }
    }
}

fn rpc_ok(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn rpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message }
    })
}

fn json_rpc_http_error(status: StatusCode, body: Value) -> Response {
    (status, Json(body)).into_response()
}

fn rpc_upstream_error_message(error: &McpError) -> &'static str {
    match error {
        McpError::Authentication => "MCP upstream authentication failed.",
        McpError::RateLimited => "MCP upstream rate limit exceeded.",
        McpError::BadRequest => "MCP upstream rejected the request.",
        McpError::Upstream(_) => "MCP upstream returned an error.",
        McpError::Timeout => "MCP upstream timed out.",
        McpError::Network => "MCP upstream is unreachable.",
        McpError::InvalidResponse => "MCP upstream returned an invalid response.",
        McpError::Rpc => "MCP upstream returned an MCP error.",
        McpError::Unsupported(_) => "Unsupported MCP feature.",
    }
}

async fn discover_and_store(state: &AppState, config: &McpServerConfig) {
    match discover_tools(state, config).await {
        Ok(tools) => {
            if let Err(error) = state
                .store
                .replace_mcp_server_tools(&config.id, &tools, Utc::now())
                .await
            {
                tracing::warn!(mcp_server = %config.name, error = %error, "failed to persist discovered MCP tools");
            }
        }
        Err(error) => {
            tracing::warn!(mcp_server = %config.name, error = %error, "initial MCP tool discovery failed");
        }
    }
}

async fn discover_tools(
    state: &AppState,
    config: &McpServerConfig,
) -> Result<Vec<McpTool>, McpError> {
    let ctx = McpServerContext {
        url: &config.url,
        auth_token: &config.auth_token,
        timeout: Duration::from_secs(config.timeout_secs),
    };
    state.mcp_client.discover_tools(&ctx).await
}

async fn run_mcp_test(state: &AppState, config: &McpServerConfig) -> McpServerTestResponse {
    let started = Instant::now();
    let result = discover_tools(state, config).await;
    let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    match result {
        Ok(tools) => {
            let tool_count = tools.len();
            McpServerTestResponse {
                ok: true,
                latency_ms,
                tool_count,
                tools,
                message: format!("连接成功，发现 {tool_count} 个 MCP 工具"),
            }
        }
        Err(error) => {
            tracing::warn!(mcp_server = %config.name, error = %error, "MCP connectivity test failed");
            McpServerTestResponse {
                ok: false,
                latency_ms,
                tool_count: 0,
                tools: Vec::new(),
                message: describe_mcp_error_zh(&error).to_owned(),
            }
        }
    }
}

/// Namespaced tool name exposed by the gateway.
pub(crate) fn exposed_tool_name(server_name: &str, tool_name: &str) -> String {
    format!("{server_name}{MCP_TOOL_SEPARATOR}{tool_name}")
}

fn to_response(config: &McpServerConfig) -> McpServerResponse {
    McpServerResponse {
        id: config.id.clone(),
        name: config.name.clone(),
        description: config.description.clone(),
        url: config.url.clone(),
        enabled: config.enabled,
        timeout_secs: config.timeout_secs,
        auth_token_masked: mask_secret(config.auth_token.expose()),
        tools: config.tools.clone(),
        tools_refreshed_at: config.tools_refreshed_at.map(format_timestamp),
        created_at: format_timestamp(config.created_at),
        updated_at: format_timestamp(config.updated_at),
    }
}

fn tool_view(server: &McpServerConfig, tool: &McpTool) -> McpToolView {
    McpToolView {
        server_id: server.id.clone(),
        server_name: server.name.clone(),
        name: tool.name.clone(),
        exposed_name: exposed_tool_name(&server.name, &tool.name),
        title: tool.title.clone(),
        description: tool.description.clone(),
        input_schema: tool.input_schema.clone(),
        annotations: tool.annotations.clone(),
    }
}

fn validate_mcp_name(raw: &str) -> Result<String, ApiError> {
    let lowered = raw.trim().to_ascii_lowercase();
    if lowered.is_empty() {
        return Err(ApiError::validation("MCP 服务名称不能为空"));
    }
    if lowered.chars().count() > 64 {
        return Err(ApiError::validation("MCP 服务名称不能超过 64 个字符"));
    }
    let valid = lowered
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && lowered
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric())
        && lowered
            .chars()
            .last()
            .is_some_and(|c| c.is_ascii_alphanumeric());
    if !valid {
        return Err(ApiError::validation(
            "MCP 服务名称仅支持小写字母、数字和连字符，且需以字母或数字开头和结尾",
        ));
    }
    Ok(lowered)
}

fn validate_mcp_timeout(timeout_secs: u64) -> Result<u64, ApiError> {
    if (1..=600).contains(&timeout_secs) {
        Ok(timeout_secs)
    } else {
        Err(ApiError::validation("超时时间需在 1 到 600 秒之间"))
    }
}

/// Validate and trim the optional bearer token. Empty means "no token".
fn validate_auth_token(raw: Option<&str>) -> Result<SecretString, ApiError> {
    let token = raw.map(str::trim).unwrap_or("");
    if token.is_empty() {
        return Ok(SecretString::new(""));
    }
    if token.chars().count() > 4096 {
        return Err(ApiError::validation("MCP 访问令牌不能超过 4096 个字符"));
    }
    if token.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(ApiError::validation("MCP 访问令牌不能包含空白或控制字符"));
    }
    Ok(SecretString::new(token))
}

/// Validate the MCP endpoint URL shape, then resolve and enforce SSRF rules
/// unless private upstreams were explicitly enabled. Loopback targets are
/// allowed for MCP servers (local MCP servers commonly listen on localhost).
async fn validate_mcp_url(state: &AppState, raw: &str) -> Result<String, ApiError> {
    let parsed = validate_base_url_shape(raw)
        .map_err(|error| ApiError::validation(error.replace("Base URL", "MCP URL")))?;
    if !state.settings.allow_private_upstreams {
        let host = parsed.host().to_owned();
        let addrs: Vec<IpAddr> = match host
            .trim_start_matches('[')
            .trim_end_matches(']')
            .parse::<IpAddr>()
        {
            Ok(ip) => vec![ip],
            Err(_) => {
                let lookup = tokio::net::lookup_host((host.as_str(), parsed.port()))
                    .await
                    .map_err(|_| {
                        ApiError::validation(format!("无法解析 MCP URL 的主机名 `{host}`"))
                    })?;
                lookup.map(|addr| addr.ip()).collect()
            }
        };
        validate_resolved_targets_for_mcp(&host, &addrs)
            .map_err(|error| ApiError::validation(error.replace("Base URL", "MCP URL")))?;
    }
    Ok(parsed.normalized)
}
