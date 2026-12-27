//! Admin CRUD and connectivity testing for LLM providers.

use std::net::IpAddr;
use std::sync::Arc;
use std::time::Instant;

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use chrono::SecondsFormat;
use gateway_core::crypto::{SecretString, mask_secret};
use gateway_core::model::{ProviderConfig, ProviderKind};
use gateway_core::net::{validate_base_url_shape, validate_resolved_targets};
use gateway_providers::registry::ProviderRegistry;
use gateway_storage::{NewProviderRecord, UpdateProviderRecord};
use uuid::Uuid;

use crate::dto::{
    CreateProviderRequest, ProviderListResponse, ProviderResponse, ProviderTestResponse,
    TestProviderRequest, UpdateProviderRequest,
};
use crate::error::{ApiError, describe_provider_error_zh, map_json_rejection};
use crate::state::{AppState, map_storage_error};

/// List all configured providers.
#[utoipa::path(
    get,
    path = "/api/v1/providers",
    tag = "providers",
    responses(
        (status = 200, description = "Provider list", body = ProviderListResponse),
        (status = 401, description = "Missing or invalid admin token", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn list_providers(State(state): State<Arc<AppState>>) -> Json<ProviderListResponse> {
    let configs = state.list_provider_configs().await;
    let items: Vec<ProviderResponse> = configs.iter().map(to_response).collect();
    let total = items.len();
    Json(ProviderListResponse { items, total })
}

/// Fetch a single provider.
#[utoipa::path(
    get,
    path = "/api/v1/providers/{id}",
    tag = "providers",
    params(("id" = String, Path, description = "Provider id")),
    responses(
        (status = 200, description = "Provider", body = ProviderResponse),
        (status = 404, description = "Provider not found", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn get_provider(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<ProviderResponse>, ApiError> {
    let config = state
        .find_provider(&id)
        .await
        .ok_or_else(|| ApiError::not_found("供应商不存在"))?;
    Ok(Json(to_response(&config)))
}

/// Create a provider and encrypt its API key at rest.
#[utoipa::path(
    post,
    path = "/api/v1/providers",
    tag = "providers",
    request_body = CreateProviderRequest,
    responses(
        (status = 201, description = "Provider created", body = ProviderResponse),
        (status = 400, description = "Validation error", body = gateway_core::error::ErrorEnvelope),
        (status = 409, description = "Duplicate provider name", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn create_provider(
    State(state): State<Arc<AppState>>,
    payload: Result<Json<CreateProviderRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<ProviderResponse>), ApiError> {
    let Json(request) = payload.map_err(map_json_rejection)?;
    let name = validate_name(&request.name)?;
    let models = normalize_models(&request.models)?;
    let timeout_secs = validate_timeout(request.timeout_secs)?;
    let base_url = validate_upstream_url(&state, request.kind, &request.base_url).await?;

    let api_key = request.api_key.unwrap_or_default().trim().to_owned();
    let encrypted = state
        .cipher
        .encrypt(&api_key)
        .map_err(|error| ApiError::internal(format!("failed to encrypt provider key: {error}")))?;
    let id = Uuid::new_v4().to_string();
    state
        .store
        .create_provider(&NewProviderRecord {
            id: id.clone(),
            name,
            kind: request.kind,
            base_url,
            api_key_encrypted: encrypted,
            models,
            enabled: request.enabled,
            timeout_secs,
        })
        .await
        .map_err(map_storage_error)?;
    state.reload_providers().await?;

    let config = state
        .find_provider(&id)
        .await
        .ok_or_else(|| ApiError::internal("provider missing after creation"))?;
    Ok((StatusCode::CREATED, Json(to_response(&config))))
}

/// Replace a provider's mutable fields. Omitting `api_key` (or sending an
/// empty string) keeps the currently stored key.
#[utoipa::path(
    put,
    path = "/api/v1/providers/{id}",
    tag = "providers",
    params(("id" = String, Path, description = "Provider id")),
    request_body = UpdateProviderRequest,
    responses(
        (status = 200, description = "Provider updated", body = ProviderResponse),
        (status = 400, description = "Validation error", body = gateway_core::error::ErrorEnvelope),
        (status = 404, description = "Provider not found", body = gateway_core::error::ErrorEnvelope),
        (status = 409, description = "Duplicate provider name", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn update_provider(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    payload: Result<Json<UpdateProviderRequest>, JsonRejection>,
) -> Result<Json<ProviderResponse>, ApiError> {
    let Json(request) = payload.map_err(map_json_rejection)?;
    let existing = state
        .find_provider(&id)
        .await
        .ok_or_else(|| ApiError::not_found("供应商不存在"))?;
    let name = validate_name(&request.name)?;
    let models = normalize_models(&request.models)?;
    let timeout_secs = validate_timeout(request.timeout_secs)?;
    let base_url = validate_upstream_url(&state, request.kind, &request.base_url).await?;

    let api_key_encrypted = match request.api_key.as_deref().map(str::trim) {
        Some(key) if !key.is_empty() => state.cipher.encrypt(key).map_err(|error| {
            ApiError::internal(format!("failed to encrypt provider key: {error}"))
        })?,
        _ => state
            .cipher
            .encrypt(existing.api_key.expose())
            .map_err(|error| {
                ApiError::internal(format!("failed to re-encrypt provider key: {error}"))
            })?,
    };
    state
        .store
        .update_provider(
            &id,
            &UpdateProviderRecord {
                name,
                kind: request.kind,
                base_url,
                api_key_encrypted,
                models,
                enabled: request.enabled,
                timeout_secs,
            },
        )
        .await
        .map_err(map_storage_error)?
        .ok_or_else(|| ApiError::not_found("供应商不存在"))?;
    state.reload_providers().await?;

    let config = state
        .find_provider(&id)
        .await
        .ok_or_else(|| ApiError::internal("provider missing after update"))?;
    Ok(Json(to_response(&config)))
}

/// Delete a provider.
#[utoipa::path(
    delete,
    path = "/api/v1/providers/{id}",
    tag = "providers",
    params(("id" = String, Path, description = "Provider id")),
    responses(
        (status = 204, description = "Provider deleted"),
        (status = 404, description = "Provider not found", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn delete_provider(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let deleted = state
        .store
        .delete_provider(&id)
        .await
        .map_err(map_storage_error)?;
    if !deleted {
        return Err(ApiError::not_found("供应商不存在"));
    }
    state.reload_providers().await?;
    state.reload_gateway_keys().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Test connectivity to a configured upstream using its stored credentials.
/// Upstream failures return `200` with `ok: false` and a sanitized message.
#[utoipa::path(
    post,
    path = "/api/v1/providers/{id}/test",
    tag = "providers",
    params(("id" = String, Path, description = "Provider id")),
    responses(
        (status = 200, description = "Connectivity test result", body = ProviderTestResponse),
        (status = 404, description = "Provider not found", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn test_provider(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<ProviderTestResponse>, ApiError> {
    let config = state
        .find_provider(&id)
        .await
        .ok_or_else(|| ApiError::not_found("供应商不存在"))?;
    let response = run_connection_test(
        &state,
        config.kind,
        &config.base_url,
        &config.api_key,
        config.timeout_secs,
        &config.id,
    )
    .await?;
    Ok(Json(response))
}

/// Test connectivity using unsaved form values before creating or editing a
/// provider. When `provider_id` is supplied and no draft API key is given, the
/// stored key of that provider is reused. Upstream failures return `200` with
/// `ok: false`, an empty `models` list and a sanitized message.
#[utoipa::path(
    post,
    path = "/api/v1/providers/test",
    tag = "providers",
    request_body = TestProviderRequest,
    responses(
        (status = 200, description = "Connectivity test result", body = ProviderTestResponse),
        (status = 400, description = "Validation error", body = gateway_core::error::ErrorEnvelope),
        (status = 401, description = "Missing or invalid admin token", body = gateway_core::error::ErrorEnvelope),
        (status = 404, description = "Referenced provider not found", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn test_provider_draft(
    State(state): State<Arc<AppState>>,
    payload: Result<Json<TestProviderRequest>, JsonRejection>,
) -> Result<Json<ProviderTestResponse>, ApiError> {
    let Json(request) = payload.map_err(map_json_rejection)?;
    let timeout_secs = validate_timeout(request.timeout_secs)?;
    let base_url = validate_upstream_url(&state, request.kind, &request.base_url).await?;
    let api_key = resolve_test_api_key(&state, &request).await?;
    let response = run_connection_test(
        &state,
        request.kind,
        &base_url,
        &api_key,
        timeout_secs,
        "draft",
    )
    .await?;
    Ok(Json(response))
}

async fn resolve_test_api_key(
    state: &AppState,
    request: &TestProviderRequest,
) -> Result<SecretString, ApiError> {
    let draft_key = request.api_key.as_deref().map(str::trim).unwrap_or("");
    if !draft_key.is_empty() {
        return Ok(SecretString::new(draft_key));
    }
    if let Some(provider_id) = request
        .provider_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
    {
        let existing = state
            .find_provider(provider_id)
            .await
            .ok_or_else(|| ApiError::not_found("供应商不存在"))?;
        return Ok(SecretString::new(existing.api_key.expose()));
    }
    Ok(SecretString::new(""))
}

async fn run_connection_test(
    state: &AppState,
    kind: ProviderKind,
    base_url: &str,
    api_key: &SecretString,
    timeout_secs: u64,
    provider_ref: &str,
) -> Result<ProviderTestResponse, ApiError> {
    let adapter = state.registry.for_kind(kind)?;
    let ctx = ProviderRegistry::context(base_url, api_key, timeout_secs);
    let started = Instant::now();
    let result = adapter.test_connection(&ctx).await;
    let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let response = match result {
        Ok(test) => ProviderTestResponse {
            ok: true,
            latency_ms,
            model_count: test.model_count,
            models: test.models,
            message: match test.model_count {
                Some(count) => format!("连接成功，上游返回 {count} 个模型"),
                None => "连接成功".to_owned(),
            },
        },
        Err(error) => {
            tracing::warn!(provider = %provider_ref, error = %error, "provider connectivity test failed");
            ProviderTestResponse {
                ok: false,
                latency_ms,
                model_count: None,
                models: Vec::new(),
                message: describe_provider_error_zh(&error).to_owned(),
            }
        }
    };
    Ok(response)
}

fn to_response(config: &ProviderConfig) -> ProviderResponse {
    ProviderResponse {
        id: config.id.clone(),
        name: config.name.clone(),
        kind: config.kind,
        base_url: config.base_url.clone(),
        models: config.models.clone(),
        enabled: config.enabled,
        timeout_secs: config.timeout_secs,
        api_key_masked: mask_secret(config.api_key.expose()),
        created_at: format_timestamp(config.created_at),
        updated_at: format_timestamp(config.updated_at),
    }
}

fn format_timestamp(value: chrono::DateTime<chrono::Utc>) -> String {
    value.to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn validate_name(raw: &str) -> Result<String, ApiError> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(ApiError::validation("供应商名称不能为空"));
    }
    if name.chars().count() > 64 {
        return Err(ApiError::validation("供应商名称不能超过 64 个字符"));
    }
    if name.chars().any(char::is_control) {
        return Err(ApiError::validation("供应商名称不能包含控制字符"));
    }
    Ok(name.to_owned())
}

fn normalize_models(raw: &[String]) -> Result<Vec<String>, ApiError> {
    let mut models: Vec<String> = Vec::new();
    for item in raw {
        let model = item.trim();
        if model.is_empty() {
            continue;
        }
        if model.chars().count() > 128 {
            let preview: String = model.chars().take(32).collect();
            return Err(ApiError::validation(format!(
                "模型名 `{preview}...` 过长（最多 128 个字符）"
            )));
        }
        if model.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(ApiError::validation(format!(
                "模型名 `{model}` 不能包含空白或控制字符"
            )));
        }
        if !models.iter().any(|existing| existing == model) {
            models.push(model.to_owned());
        }
    }
    if models.is_empty() {
        return Err(ApiError::validation("至少需要配置一个模型"));
    }
    if models.len() > 200 {
        return Err(ApiError::validation("单个供应商最多配置 200 个模型"));
    }
    Ok(models)
}

fn validate_timeout(timeout_secs: u64) -> Result<u64, ApiError> {
    if (1..=600).contains(&timeout_secs) {
        Ok(timeout_secs)
    } else {
        Err(ApiError::validation("超时时间需在 1 到 600 秒之间"))
    }
}

/// Validate URL shape, then resolve and enforce SSRF rules unless private
/// upstreams were explicitly enabled for this deployment.
async fn validate_upstream_url(
    state: &AppState,
    kind: ProviderKind,
    raw: &str,
) -> Result<String, ApiError> {
    let parsed = validate_base_url_shape(raw).map_err(ApiError::validation)?;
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
                        ApiError::validation(format!("无法解析 Base URL 的主机名 `{host}`"))
                    })?;
                lookup.map(|addr| addr.ip()).collect()
            }
        };
        validate_resolved_targets(kind, &host, &addrs).map_err(ApiError::validation)?;
    }
    Ok(parsed.normalized)
}
