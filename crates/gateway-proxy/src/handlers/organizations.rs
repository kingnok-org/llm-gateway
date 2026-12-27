//! Admin CRUD for organizations.

use std::sync::Arc;

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use gateway_auth::{generate_gateway_key, hash_gateway_key};
use gateway_core::crypto::mask_secret;
use gateway_storage::{NewOrganizationRecord, OrganizationRecord, UpdateOrganizationRecord};
use uuid::Uuid;

use crate::dto::{
    CreateOrganizationRequest, OrganizationListResponse, OrganizationResponse,
    UpdateOrganizationRequest,
};
use crate::error::{ApiError, map_json_rejection};
use crate::handlers::common::{
    format_timestamp, validate_description, validate_name, validate_provider_ids,
};
use crate::state::{AppState, map_storage_error};

/// List all organizations.
#[utoipa::path(
    get,
    path = "/api/v1/organizations",
    tag = "organizations",
    responses(
        (status = 200, description = "Organization list", body = OrganizationListResponse),
        (status = 401, description = "Missing or invalid admin token", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn list_organizations(
    State(state): State<Arc<AppState>>,
) -> Result<Json<OrganizationListResponse>, ApiError> {
    let records = state
        .store
        .list_organizations()
        .await
        .map_err(map_storage_error)?;
    let items: Vec<OrganizationResponse> = records.iter().map(to_response).collect();
    let total = items.len();
    Ok(Json(OrganizationListResponse { items, total }))
}

/// Fetch a single organization.
#[utoipa::path(
    get,
    path = "/api/v1/organizations/{id}",
    tag = "organizations",
    params(("id" = String, Path, description = "Organization id")),
    responses(
        (status = 200, description = "Organization", body = OrganizationResponse),
        (status = 404, description = "Organization not found", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn get_organization(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<OrganizationResponse>, ApiError> {
    let record = state
        .store
        .get_organization(&id)
        .await
        .map_err(map_storage_error)?
        .ok_or_else(|| ApiError::not_found("组织不存在"))?;
    Ok(Json(to_response(&record)))
}

/// Create an organization.
#[utoipa::path(
    post,
    path = "/api/v1/organizations",
    tag = "organizations",
    request_body = CreateOrganizationRequest,
    responses(
        (status = 201, description = "Organization created", body = OrganizationResponse),
        (status = 400, description = "Validation error", body = gateway_core::error::ErrorEnvelope),
        (status = 409, description = "Duplicate organization name or code", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn create_organization(
    State(state): State<Arc<AppState>>,
    payload: Result<Json<CreateOrganizationRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<OrganizationResponse>), ApiError> {
    let Json(request) = payload.map_err(map_json_rejection)?;
    let name = validate_name(&request.name, "组织")?;
    let code = validate_code(&request.code)?;
    let description = validate_description(&request.description, "组织描述")?;
    let provider_ids = validate_provider_ids(&state, &request.provider_ids).await?;
    let plaintext_key = generate_gateway_key();
    let api_key_hash = hash_gateway_key(&plaintext_key);
    let api_key_masked = mask_secret(&plaintext_key).unwrap_or_default();
    let id = Uuid::new_v4().to_string();
    let record = state
        .store
        .create_organization(&NewOrganizationRecord {
            id,
            name,
            code,
            description,
            enabled: request.enabled,
            api_key_hash,
            api_key_masked,
            provider_ids,
        })
        .await
        .map_err(map_storage_error)?;
    state.reload_gateway_keys().await?;
    let mut response = to_response(&record);
    response.api_key = Some(plaintext_key);
    Ok((StatusCode::CREATED, Json(response)))
}

/// Replace an organization's mutable fields.
#[utoipa::path(
    put,
    path = "/api/v1/organizations/{id}",
    tag = "organizations",
    params(("id" = String, Path, description = "Organization id")),
    request_body = UpdateOrganizationRequest,
    responses(
        (status = 200, description = "Organization updated", body = OrganizationResponse),
        (status = 400, description = "Validation error", body = gateway_core::error::ErrorEnvelope),
        (status = 404, description = "Organization not found", body = gateway_core::error::ErrorEnvelope),
        (status = 409, description = "Duplicate organization name or code", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn update_organization(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    payload: Result<Json<UpdateOrganizationRequest>, JsonRejection>,
) -> Result<Json<OrganizationResponse>, ApiError> {
    let Json(request) = payload.map_err(map_json_rejection)?;
    let name = validate_name(&request.name, "组织")?;
    let code = validate_code(&request.code)?;
    let description = validate_description(&request.description, "组织描述")?;
    let provider_ids = validate_provider_ids(&state, &request.provider_ids).await?;
    let record = state
        .store
        .update_organization(
            &id,
            &UpdateOrganizationRecord {
                name,
                code,
                description,
                enabled: request.enabled,
                provider_ids,
            },
        )
        .await
        .map_err(map_storage_error)?
        .ok_or_else(|| ApiError::not_found("组织不存在"))?;
    state.reload_gateway_keys().await?;
    Ok(Json(to_response(&record)))
}

/// Delete an organization. Users and applications belonging to it are kept
/// with their organization reference cleared.
#[utoipa::path(
    delete,
    path = "/api/v1/organizations/{id}",
    tag = "organizations",
    params(("id" = String, Path, description = "Organization id")),
    responses(
        (status = 204, description = "Organization deleted"),
        (status = 404, description = "Organization not found", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn delete_organization(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let deleted = state
        .store
        .delete_organization(&id)
        .await
        .map_err(map_storage_error)?;
    if !deleted {
        return Err(ApiError::not_found("组织不存在"));
    }
    state.reload_gateway_keys().await?;
    Ok(StatusCode::NO_CONTENT)
}

fn validate_code(raw: &str) -> Result<String, ApiError> {
    let code = raw.trim();
    if code.is_empty() {
        return Err(ApiError::validation("组织编码不能为空"));
    }
    if code.chars().count() > 32 {
        return Err(ApiError::validation("组织编码不能超过 32 个字符"));
    }
    if !code
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(ApiError::validation(
            "组织编码仅支持字母、数字、短横线和下划线",
        ));
    }
    Ok(code.to_owned())
}

fn to_response(record: &OrganizationRecord) -> OrganizationResponse {
    OrganizationResponse {
        id: record.id.clone(),
        name: record.name.clone(),
        code: record.code.clone(),
        description: record.description.clone(),
        enabled: record.enabled,
        api_key_masked: record.api_key_masked.clone(),
        api_key: None,
        provider_ids: record.provider_ids.clone(),
        created_at: format_timestamp(record.created_at),
        updated_at: format_timestamp(record.updated_at),
    }
}
