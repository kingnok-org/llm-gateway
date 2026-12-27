//! Admin CRUD for applications.

use std::sync::Arc;

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use gateway_auth::{generate_gateway_key, hash_gateway_key};
use gateway_core::crypto::mask_secret;
use gateway_storage::{ApplicationRecord, NewApplicationRecord, UpdateApplicationRecord};
use uuid::Uuid;

use crate::dto::{
    ApplicationListResponse, ApplicationResponse, CreateApplicationRequest,
    UpdateApplicationRequest,
};
use crate::error::{ApiError, map_json_rejection};
use crate::handlers::common::{
    format_timestamp, normalize_optional_id, validate_description, validate_name,
    validate_provider_ids,
};
use crate::state::{AppState, map_storage_error};

/// List all applications.
#[utoipa::path(
    get,
    path = "/api/v1/applications",
    tag = "applications",
    responses(
        (status = 200, description = "Application list", body = ApplicationListResponse),
        (status = 401, description = "Missing or invalid admin token", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn list_applications(
    State(state): State<Arc<AppState>>,
) -> Result<Json<ApplicationListResponse>, ApiError> {
    let records = state
        .store
        .list_applications()
        .await
        .map_err(map_storage_error)?;
    let items: Vec<ApplicationResponse> = records.iter().map(to_response).collect();
    let total = items.len();
    Ok(Json(ApplicationListResponse { items, total }))
}

/// Fetch a single application.
#[utoipa::path(
    get,
    path = "/api/v1/applications/{id}",
    tag = "applications",
    params(("id" = String, Path, description = "Application id")),
    responses(
        (status = 200, description = "Application", body = ApplicationResponse),
        (status = 404, description = "Application not found", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn get_application(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<ApplicationResponse>, ApiError> {
    let record = state
        .store
        .get_application(&id)
        .await
        .map_err(map_storage_error)?
        .ok_or_else(|| ApiError::not_found("应用不存在"))?;
    Ok(Json(to_response(&record)))
}

/// Create an application.
#[utoipa::path(
    post,
    path = "/api/v1/applications",
    tag = "applications",
    request_body = CreateApplicationRequest,
    responses(
        (status = 201, description = "Application created", body = ApplicationResponse),
        (status = 400, description = "Validation error", body = gateway_core::error::ErrorEnvelope),
        (status = 409, description = "Duplicate application name", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn create_application(
    State(state): State<Arc<AppState>>,
    payload: Result<Json<CreateApplicationRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<ApplicationResponse>), ApiError> {
    let Json(request) = payload.map_err(map_json_rejection)?;
    let name = validate_name(&request.name, "应用")?;
    let description = validate_description(&request.description, "应用描述")?;
    let organization_id = resolve_organization_id(
        &state,
        normalize_optional_id(request.organization_id.as_deref()),
    )
    .await?;
    let owner_id =
        resolve_owner_id(&state, normalize_optional_id(request.owner_id.as_deref())).await?;
    let provider_ids = validate_provider_ids(&state, &request.provider_ids).await?;
    let plaintext_key = generate_gateway_key();
    let api_key_hash = hash_gateway_key(&plaintext_key);
    let api_key_masked = mask_secret(&plaintext_key).unwrap_or_default();
    let id = Uuid::new_v4().to_string();
    let record = state
        .store
        .create_application(&NewApplicationRecord {
            id,
            name,
            description,
            organization_id,
            owner_id,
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

/// Replace an application's mutable fields.
#[utoipa::path(
    put,
    path = "/api/v1/applications/{id}",
    tag = "applications",
    params(("id" = String, Path, description = "Application id")),
    request_body = UpdateApplicationRequest,
    responses(
        (status = 200, description = "Application updated", body = ApplicationResponse),
        (status = 400, description = "Validation error", body = gateway_core::error::ErrorEnvelope),
        (status = 404, description = "Application not found", body = gateway_core::error::ErrorEnvelope),
        (status = 409, description = "Duplicate application name", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn update_application(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    payload: Result<Json<UpdateApplicationRequest>, JsonRejection>,
) -> Result<Json<ApplicationResponse>, ApiError> {
    let Json(request) = payload.map_err(map_json_rejection)?;
    let name = validate_name(&request.name, "应用")?;
    let description = validate_description(&request.description, "应用描述")?;
    let organization_id = resolve_organization_id(
        &state,
        normalize_optional_id(request.organization_id.as_deref()),
    )
    .await?;
    let owner_id =
        resolve_owner_id(&state, normalize_optional_id(request.owner_id.as_deref())).await?;
    let provider_ids = validate_provider_ids(&state, &request.provider_ids).await?;
    let record = state
        .store
        .update_application(
            &id,
            &UpdateApplicationRecord {
                name,
                description,
                organization_id,
                owner_id,
                enabled: request.enabled,
                provider_ids,
            },
        )
        .await
        .map_err(map_storage_error)?
        .ok_or_else(|| ApiError::not_found("应用不存在"))?;
    state.reload_gateway_keys().await?;
    Ok(Json(to_response(&record)))
}

/// Delete an application.
#[utoipa::path(
    delete,
    path = "/api/v1/applications/{id}",
    tag = "applications",
    params(("id" = String, Path, description = "Application id")),
    responses(
        (status = 204, description = "Application deleted"),
        (status = 404, description = "Application not found", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn delete_application(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let deleted = state
        .store
        .delete_application(&id)
        .await
        .map_err(map_storage_error)?;
    if !deleted {
        return Err(ApiError::not_found("应用不存在"));
    }
    state.reload_gateway_keys().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn resolve_organization_id(
    state: &AppState,
    organization_id: Option<String>,
) -> Result<Option<String>, ApiError> {
    let Some(organization_id) = organization_id else {
        return Ok(None);
    };
    let exists = state
        .store
        .get_organization(&organization_id)
        .await
        .map_err(map_storage_error)?
        .is_some();
    if !exists {
        return Err(ApiError::validation("所属组织不存在"));
    }
    Ok(Some(organization_id))
}

async fn resolve_owner_id(
    state: &AppState,
    owner_id: Option<String>,
) -> Result<Option<String>, ApiError> {
    let Some(owner_id) = owner_id else {
        return Ok(None);
    };
    let exists = state
        .store
        .get_user(&owner_id)
        .await
        .map_err(map_storage_error)?
        .is_some();
    if !exists {
        return Err(ApiError::validation("负责人不存在"));
    }
    Ok(Some(owner_id))
}

fn to_response(record: &ApplicationRecord) -> ApplicationResponse {
    ApplicationResponse {
        id: record.id.clone(),
        name: record.name.clone(),
        description: record.description.clone(),
        organization_id: record.organization_id.clone(),
        organization_name: record.organization_name.clone(),
        owner_id: record.owner_id.clone(),
        owner_name: record.owner_name.clone(),
        enabled: record.enabled,
        api_key_masked: record.api_key_masked.clone(),
        api_key: None,
        provider_ids: record.provider_ids.clone(),
        created_at: format_timestamp(record.created_at),
        updated_at: format_timestamp(record.updated_at),
    }
}
