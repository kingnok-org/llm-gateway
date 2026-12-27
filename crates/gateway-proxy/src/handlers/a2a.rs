//! A2A agent discovery registry: public registration/discovery endpoints for
//! external agents plus admin visibility and cleanup endpoints.

use std::collections::BTreeMap;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use gateway_a2a::A2aInvokeContext;
use gateway_core::a2a::AgentCard;
use gateway_core::net::{validate_base_url_shape, validate_resolved_targets_for_mcp};
use serde_json::Value;
use uuid::Uuid;

use crate::dto::{
    A2aActionResult, A2aAgentListResponse, A2aAgentResponse, A2aAgentsResponse, A2aErrorResponse,
    A2aHealthResponse, A2aInvokeRequest, A2aInvokeResponse, A2aMetadataResponse,
    A2aRegistryStatusResponse, A2aUrlRequest,
};
use crate::error::{ApiError, describe_a2a_call_error_zh, map_json_rejection};
use crate::handlers::common::format_timestamp;
use crate::state::{A2aAgentEntry, AppState};

/// Default per-request timeout when calling an external A2A agent for testing.
const DEFAULT_A2A_INVOKE_TIMEOUT_SECS: u64 = 60;
/// Maximum per-request timeout when calling an external A2A agent for testing.
const MAX_A2A_INVOKE_TIMEOUT_SECS: u64 = 600;

/// Register or renew an external A2A agent card. The agent URL is the registry
/// key; re-registering an existing URL replaces the card and refreshes
/// `last_seen` (matching python-a2a periodic registration behaviour).
#[utoipa::path(
    post,
    path = "/registry/register",
    tag = "a2a",
    request_body = AgentCard,
    responses(
        (status = 200, description = "Agent registered or renewed", body = A2aActionResult),
        (status = 400, description = "Invalid agent card", body = A2aActionResult)
    )
)]
pub async fn register_agent(
    State(state): State<Arc<AppState>>,
    payload: Result<Json<AgentCard>, JsonRejection>,
) -> (StatusCode, Json<A2aActionResult>) {
    let Json(card) = match payload {
        Ok(payload) => payload,
        Err(_) => return action_failure(StatusCode::BAD_REQUEST, "Invalid JSON payload"),
    };
    let card = match normalize_agent_card(card) {
        Ok(card) => card,
        Err(message) => return action_failure(StatusCode::BAD_REQUEST, message),
    };
    state.register_a2a_agent(card).await;
    (
        StatusCode::OK,
        Json(A2aActionResult {
            success: true,
            error: None,
        }),
    )
}

/// Refresh the heartbeat timestamp of a registered A2A agent.
#[utoipa::path(
    post,
    path = "/registry/heartbeat",
    tag = "a2a",
    request_body = A2aUrlRequest,
    responses(
        (status = 200, description = "Heartbeat accepted", body = A2aActionResult),
        (status = 400, description = "Missing URL", body = A2aActionResult),
        (status = 404, description = "Agent not registered", body = A2aActionResult)
    )
)]
pub async fn heartbeat_agent(
    State(state): State<Arc<AppState>>,
    payload: Result<Json<A2aUrlRequest>, JsonRejection>,
) -> (StatusCode, Json<A2aActionResult>) {
    let url = match extract_agent_url(payload) {
        Ok(url) => url,
        Err(response) => return response,
    };
    if state.heartbeat_a2a_agent(&url).await {
        (
            StatusCode::OK,
            Json(A2aActionResult {
                success: true,
                error: None,
            }),
        )
    } else {
        action_failure(StatusCode::NOT_FOUND, "Agent not registered")
    }
}

/// Remove an A2A agent registration by URL. Unregistering an unknown URL
/// returns `200` with `success: false`, matching the reference registry.
#[utoipa::path(
    post,
    path = "/registry/unregister",
    tag = "a2a",
    request_body = A2aUrlRequest,
    responses(
        (status = 200, description = "Unregistration result", body = A2aActionResult),
        (status = 400, description = "Missing URL", body = A2aActionResult)
    )
)]
pub async fn unregister_agent(
    State(state): State<Arc<AppState>>,
    payload: Result<Json<A2aUrlRequest>, JsonRejection>,
) -> (StatusCode, Json<A2aActionResult>) {
    let url = match extract_agent_url(payload) {
        Ok(url) => url,
        Err(response) => return response,
    };
    let removed = state.unregister_a2a_agent(&url).await;
    (
        StatusCode::OK,
        Json(A2aActionResult {
            success: removed,
            error: None,
        }),
    )
}

/// List all registered agent cards as a bare JSON array.
#[utoipa::path(
    get,
    path = "/registry/agents",
    tag = "a2a",
    responses(
        (status = 200, description = "Registered agent cards", body = Vec<AgentCard>)
    )
)]
pub async fn list_registry_agents(State(state): State<Arc<AppState>>) -> Json<Vec<AgentCard>> {
    let cards = state
        .list_a2a_agents()
        .await
        .into_iter()
        .map(|entry| entry.card)
        .collect();
    Json(cards)
}

/// Fetch one registered agent card by endpoint URL.
#[utoipa::path(
    get,
    path = "/registry/agents/{url}",
    tag = "a2a",
    params(("url" = String, Path, description = "Agent endpoint URL")),
    responses(
        (status = 200, description = "Agent card", body = AgentCard),
        (status = 404, description = "Agent not found", body = A2aErrorResponse)
    )
)]
pub async fn get_registry_agent(
    State(state): State<Arc<AppState>>,
    Path(url): Path<String>,
) -> Result<Json<AgentCard>, (StatusCode, Json<A2aErrorResponse>)> {
    let key = url.trim();
    match state.find_a2a_agent(key).await {
        Some(entry) => Ok(Json(entry.card)),
        None => Err((
            StatusCode::NOT_FOUND,
            Json(A2aErrorResponse {
                error: "Agent not found".to_owned(),
            }),
        )),
    }
}

/// List all registered agent cards in the Google A2A demo `{ agents: [...] }`
/// envelope used by `/a2a/agents`.
#[utoipa::path(
    get,
    path = "/a2a/agents",
    tag = "a2a",
    responses(
        (status = 200, description = "Registered agent cards envelope", body = A2aAgentsResponse)
    )
)]
pub async fn list_a2a_agents_compat(State(state): State<Arc<AppState>>) -> Json<A2aAgentsResponse> {
    let agents = state
        .list_a2a_agents()
        .await
        .into_iter()
        .map(|entry| entry.card)
        .collect();
    Json(A2aAgentsResponse { agents })
}

/// Serve the central registry's own A2A agent card. Mounted at
/// `/.well-known/agent.json`, `/a2a/agent.json` and `/agent.json`.
#[utoipa::path(
    get,
    path = "/.well-known/agent.json",
    tag = "a2a",
    responses(
        (status = 200, description = "Central registry agent card", body = AgentCard)
    )
)]
pub async fn registry_agent_card(State(state): State<Arc<AppState>>) -> Json<AgentCard> {
    Json(central_registry_card(&state))
}

/// Health probe for the A2A compatibility surface.
#[utoipa::path(
    get,
    path = "/a2a/health",
    tag = "a2a",
    responses(
        (status = 200, description = "Registry is alive", body = A2aHealthResponse)
    )
)]
pub async fn a2a_health() -> Json<A2aHealthResponse> {
    Json(A2aHealthResponse {
        status: "ok".to_owned(),
    })
}

/// Metadata advertised by the A2A compatibility surface.
#[utoipa::path(
    get,
    path = "/a2a/metadata",
    tag = "a2a",
    responses(
        (status = 200, description = "Registry metadata", body = A2aMetadataResponse)
    )
)]
pub async fn a2a_metadata() -> Json<A2aMetadataResponse> {
    Json(A2aMetadataResponse {
        agent_type: "A2aRegistry".to_owned(),
        capabilities: vec!["agent_discovery".to_owned(), "registry".to_owned()],
        version: env!("CARGO_PKG_VERSION").to_owned(),
    })
}

/// Admin view of all registered A2A agents with heartbeat and online state.
#[utoipa::path(
    get,
    path = "/api/v1/a2a/agents",
    tag = "a2a",
    responses(
        (status = 200, description = "Registered A2A agents", body = A2aAgentListResponse),
        (status = 401, description = "Missing or invalid admin token", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn list_a2a_agents(State(state): State<Arc<AppState>>) -> Json<A2aAgentListResponse> {
    let entries = state.list_a2a_agents().await;
    let now = Utc::now();
    let max_age_secs = state.settings.a2a_max_age_secs;
    let items: Vec<A2aAgentResponse> = entries
        .iter()
        .map(|entry| to_agent_response(entry, now, max_age_secs))
        .collect();
    let online = items.iter().filter(|item| item.online).count();
    let total = items.len();
    Json(A2aAgentListResponse {
        items,
        total,
        online,
        offline: total.saturating_sub(online),
    })
}

/// Admin detail view of one registered A2A agent.
#[utoipa::path(
    get,
    path = "/api/v1/a2a/agents/{url}",
    tag = "a2a",
    params(("url" = String, Path, description = "Agent endpoint URL (URL-encoded)")),
    responses(
        (status = 200, description = "Registered A2A agent", body = A2aAgentResponse),
        (status = 401, description = "Missing or invalid admin token", body = gateway_core::error::ErrorEnvelope),
        (status = 404, description = "Agent not found", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn get_a2a_agent(
    State(state): State<Arc<AppState>>,
    Path(url): Path<String>,
) -> Result<Json<A2aAgentResponse>, ApiError> {
    let key = url.trim();
    let entry = state
        .find_a2a_agent(key)
        .await
        .ok_or_else(|| ApiError::not_found("A2A Agent 不存在"))?;
    Ok(Json(to_agent_response(
        &entry,
        Utc::now(),
        state.settings.a2a_max_age_secs,
    )))
}

/// Admin removal of an A2A agent registration (equivalent to unregistering it
/// through the public endpoint).
#[utoipa::path(
    delete,
    path = "/api/v1/a2a/agents/{url}",
    tag = "a2a",
    params(("url" = String, Path, description = "Agent endpoint URL (URL-encoded)")),
    responses(
        (status = 204, description = "Agent unregistered"),
        (status = 401, description = "Missing or invalid admin token", body = gateway_core::error::ErrorEnvelope),
        (status = 404, description = "Agent not found", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn delete_a2a_agent(
    State(state): State<Arc<AppState>>,
    Path(url): Path<String>,
) -> Result<StatusCode, ApiError> {
    let key = url.trim();
    if state.unregister_a2a_agent(key).await {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found("A2A Agent 不存在"))
    }
}

/// Admin view of registry settings, central card and agent counts.
#[utoipa::path(
    get,
    path = "/api/v1/a2a/status",
    tag = "a2a",
    responses(
        (status = 200, description = "A2A registry status", body = A2aRegistryStatusResponse),
        (status = 401, description = "Missing or invalid admin token", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn a2a_registry_status(
    State(state): State<Arc<AppState>>,
) -> Json<A2aRegistryStatusResponse> {
    let entries = state.list_a2a_agents().await;
    let now = Utc::now();
    let max_age_secs = state.settings.a2a_max_age_secs;
    let online = entries
        .iter()
        .filter(|entry| is_online(entry, now, max_age_secs))
        .count();
    let total = entries.len();
    let registry_card = central_registry_card(&state);
    Json(A2aRegistryStatusResponse {
        name: registry_card.name.clone(),
        description: registry_card.description.clone(),
        url: registry_card.url.clone(),
        registry_card,
        max_age_secs,
        prune_interval_secs: state.settings.a2a_prune_interval_secs,
        total,
        online,
        offline: total.saturating_sub(online),
    })
}

/// Test-invoke a registered A2A agent with a text message.
///
/// The agent is looked up in the in-memory registry by its registered URL, its
/// endpoint is re-validated against the SSRF rules (loopback allowed, private
/// networks blocked unless `GATEWAY_ALLOW_PRIVATE_UPSTREAMS=true`), and the
/// message is delivered using `python_a2a` `tasks/send` with fallback to the
/// Google A2A `message/send` JSON-RPC method. Upstream failures return `200`
/// with `ok: false` and a sanitized message (never the raw upstream body).
#[utoipa::path(
    post,
    path = "/api/v1/a2a/agents/{url}",
    tag = "a2a",
    params(("url" = String, Path, description = "Agent endpoint URL (URL-encoded)")),
    request_body = A2aInvokeRequest,
    responses(
        (status = 200, description = "A2A agent test call result", body = A2aInvokeResponse),
        (status = 400, description = "Invalid message, timeout or agent endpoint", body = gateway_core::error::ErrorEnvelope),
        (status = 401, description = "Missing or invalid admin token", body = gateway_core::error::ErrorEnvelope),
        (status = 404, description = "Agent not found", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn invoke_a2a_agent(
    State(state): State<Arc<AppState>>,
    Path(url): Path<String>,
    payload: Result<Json<A2aInvokeRequest>, JsonRejection>,
) -> Result<Json<A2aInvokeResponse>, ApiError> {
    let Json(request) = payload.map_err(map_json_rejection)?;
    let key = url.trim();
    let entry = state
        .find_a2a_agent(key)
        .await
        .ok_or_else(|| ApiError::not_found("A2A Agent 不存在"))?;
    let message = request.message.trim().to_owned();
    if message.is_empty() {
        return Err(ApiError::validation("测试消息不能为空"));
    }
    let timeout_secs = match request.timeout_secs {
        None => DEFAULT_A2A_INVOKE_TIMEOUT_SECS,
        Some(secs) if (1..=MAX_A2A_INVOKE_TIMEOUT_SECS).contains(&secs) => secs,
        Some(_) => {
            return Err(ApiError::validation(format!(
                "超时时间必须在 1-{MAX_A2A_INVOKE_TIMEOUT_SECS} 秒之间"
            )));
        }
    };
    let target_url = validate_a2a_target_url(&state, &entry.card.url).await?;
    let ctx = A2aInvokeContext {
        url: &target_url,
        timeout: Duration::from_secs(timeout_secs),
    };
    let started = Instant::now();
    let result = state.a2a_client.invoke(&ctx, &message).await;
    let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let response = match result {
        Ok(result) => {
            let state_label = result.state;
            let reply = result.reply;
            let message = match state_label.as_deref() {
                Some(state) if state.eq_ignore_ascii_case("failed") => {
                    "Agent 返回了失败状态（status.state=failed）".to_owned()
                }
                Some(state) if state.eq_ignore_ascii_case("completed") => {
                    "Agent 调用成功".to_owned()
                }
                _ if reply.is_some() => "Agent 调用成功".to_owned(),
                _ => "Agent 已响应，但未包含文本回复".to_owned(),
            };
            A2aInvokeResponse {
                ok: true,
                latency_ms,
                state: state_label,
                reply,
                result: Some(result.result),
                message,
            }
        }
        Err(error) => {
            tracing::warn!(
                agent = %entry.card.name,
                error = %error,
                "A2A agent test call failed"
            );
            A2aInvokeResponse {
                ok: false,
                latency_ms,
                state: None,
                reply: None,
                result: None,
                message: describe_a2a_call_error_zh(&error).to_owned(),
            }
        }
    };
    Ok(Json(response))
}

/// Validate the registered agent endpoint immediately before invoking it.
///
/// Registration only validates URL shape (matching the reference registry),
/// so DNS resolution and SSRF checks are enforced here at call time. Loopback
/// targets are allowed (local agents commonly listen on localhost); private
/// networks stay blocked unless explicitly enabled.
async fn validate_a2a_target_url(state: &AppState, raw: &str) -> Result<String, ApiError> {
    let parsed = validate_base_url_shape(raw)
        .map_err(|error| ApiError::validation(error.replace("Base URL", "Agent URL")))?;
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
                        ApiError::validation(format!("无法解析 Agent URL 的主机名 `{host}`"))
                    })?;
                lookup.map(|addr| addr.ip()).collect()
            }
        };
        validate_resolved_targets_for_mcp(&host, &addrs)
            .map_err(|error| ApiError::validation(error.replace("Base URL", "Agent URL")))?;
    }
    Ok(parsed.normalized)
}

fn extract_agent_url(
    payload: Result<Json<A2aUrlRequest>, JsonRejection>,
) -> Result<String, (StatusCode, Json<A2aActionResult>)> {
    let Json(request) = match payload {
        Ok(payload) => payload,
        Err(_) => {
            return Err(action_failure(
                StatusCode::BAD_REQUEST,
                "Invalid JSON payload",
            ));
        }
    };
    let url = request.url.trim();
    if url.is_empty() {
        return Err(action_failure(StatusCode::BAD_REQUEST, "URL is required"));
    }
    Ok(url.to_owned())
}

fn action_failure(status: StatusCode, message: &str) -> (StatusCode, Json<A2aActionResult>) {
    (
        status,
        Json(A2aActionResult {
            success: false,
            error: Some(message.to_owned()),
        }),
    )
}

fn normalize_agent_card(mut card: AgentCard) -> Result<AgentCard, &'static str> {
    let url = card.url.trim();
    if url.is_empty() {
        return Err("URL is required");
    }
    if url.chars().count() > 2048 {
        return Err("Agent URL is too long");
    }
    if url.chars().any(char::is_control) {
        return Err("Agent URL contains invalid characters");
    }
    validate_base_url_shape(url).map_err(|_| "Agent URL must be a valid http(s) URL")?;
    card.url = url.to_owned();
    for skill in &mut card.skills {
        if skill.id.trim().is_empty() {
            skill.id = Uuid::new_v4().to_string();
        }
    }
    Ok(card)
}

fn registry_base_url(state: &AppState) -> String {
    let host = state.settings.host.trim();
    let host = if host.is_empty() { "localhost" } else { host };
    let authority = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host.to_owned()
    };
    format!("http://{authority}:{}", state.settings.port)
}

fn central_registry_card(state: &AppState) -> AgentCard {
    let mut capabilities = BTreeMap::new();
    capabilities.insert("agent_discovery".to_owned(), Value::Bool(true));
    capabilities.insert("registry".to_owned(), Value::Bool(true));
    capabilities.insert("google_a2a_compatible".to_owned(), Value::Bool(true));
    capabilities.insert("parts_array_format".to_owned(), Value::Bool(true));
    AgentCard {
        name: "Central Agent Registry".to_owned(),
        description: "用于动态注册与发现的中心注册中心".to_owned(),
        url: registry_base_url(state),
        capabilities,
        ..AgentCard::default()
    }
}

fn is_online(entry: &A2aAgentEntry, now: DateTime<Utc>, max_age_secs: u64) -> bool {
    let max_age_ms = i64::try_from(max_age_secs.saturating_mul(1_000)).unwrap_or(i64::MAX);
    now.signed_duration_since(entry.last_seen)
        .num_milliseconds()
        <= max_age_ms
}

fn to_agent_response(
    entry: &A2aAgentEntry,
    now: DateTime<Utc>,
    max_age_secs: u64,
) -> A2aAgentResponse {
    let elapsed_ms = now
        .signed_duration_since(entry.last_seen)
        .num_milliseconds();
    let online = is_online(entry, now, max_age_secs);
    let last_seen_secs_ago = u64::try_from(elapsed_ms.max(0) / 1_000).unwrap_or(u64::MAX);
    let expires_in_secs = if online {
        max_age_secs.saturating_sub(last_seen_secs_ago)
    } else {
        0
    };
    A2aAgentResponse {
        card: entry.card.clone(),
        registered_at: format_timestamp(entry.registered_at),
        last_seen: format_timestamp(entry.last_seen),
        last_seen_secs_ago,
        expires_in_secs,
        online,
    }
}
