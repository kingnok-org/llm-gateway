//! Admin CRUD for users (personnel).

use std::sync::Arc;

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use gateway_auth::{generate_gateway_key, hash_gateway_key};
use gateway_core::crypto::mask_secret;
use gateway_storage::{NewUserRecord, UpdateUserRecord, UserRecord};
use uuid::Uuid;

use crate::dto::{CreateUserRequest, UpdateUserRequest, UserListResponse, UserResponse};
use crate::error::{ApiError, map_json_rejection};
use crate::handlers::common::{
    format_timestamp, normalize_optional_id, validate_name, validate_provider_ids,
};
use crate::state::{AppState, map_storage_error};

/// List all users.
#[utoipa::path(
    get,
    path = "/api/v1/users",
    tag = "users",
    responses(
        (status = 200, description = "User list", body = UserListResponse),
        (status = 401, description = "Missing or invalid admin token", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn list_users(
    State(state): State<Arc<AppState>>,
) -> Result<Json<UserListResponse>, ApiError> {
    let records = state.store.list_users().await.map_err(map_storage_error)?;
    let items: Vec<UserResponse> = records.iter().map(to_response).collect();
    let total = items.len();
    Ok(Json(UserListResponse { items, total }))
}

/// Fetch a single user.
#[utoipa::path(
    get,
    path = "/api/v1/users/{id}",
    tag = "users",
    params(("id" = String, Path, description = "User id")),
    responses(
        (status = 200, description = "User", body = UserResponse),
        (status = 404, description = "User not found", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn get_user(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<UserResponse>, ApiError> {
    let record = state
        .store
        .get_user(&id)
        .await
        .map_err(map_storage_error)?
        .ok_or_else(|| ApiError::not_found("人员不存在"))?;
    Ok(Json(to_response(&record)))
}

/// Create a user.
#[utoipa::path(
    post,
    path = "/api/v1/users",
    tag = "users",
    request_body = CreateUserRequest,
    responses(
        (status = 201, description = "User created", body = UserResponse),
        (status = 400, description = "Validation error", body = gateway_core::error::ErrorEnvelope),
        (status = 409, description = "Duplicate email", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn create_user(
    State(state): State<Arc<AppState>>,
    payload: Result<Json<CreateUserRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<UserResponse>), ApiError> {
    let Json(request) = payload.map_err(map_json_rejection)?;
    let name = validate_name(&request.name, "人员")?;
    let email = validate_email(&request.email)?;
    let phone = validate_phone(&request.phone)?;
    let role = validate_role(&request.role)?;
    let organization_id = resolve_organization_id(
        &state,
        normalize_optional_id(request.organization_id.as_deref()),
    )
    .await?;
    let provider_ids = validate_provider_ids(&state, &request.provider_ids).await?;
    let plaintext_key = generate_gateway_key();
    let api_key_hash = hash_gateway_key(&plaintext_key);
    let api_key_masked = mask_secret(&plaintext_key).unwrap_or_default();
    let id = Uuid::new_v4().to_string();
    let record = state
        .store
        .create_user(&NewUserRecord {
            id,
            name,
            email,
            phone,
            role,
            organization_id,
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

/// Replace a user's mutable fields.
#[utoipa::path(
    put,
    path = "/api/v1/users/{id}",
    tag = "users",
    params(("id" = String, Path, description = "User id")),
    request_body = UpdateUserRequest,
    responses(
        (status = 200, description = "User updated", body = UserResponse),
        (status = 400, description = "Validation error", body = gateway_core::error::ErrorEnvelope),
        (status = 404, description = "User not found", body = gateway_core::error::ErrorEnvelope),
        (status = 409, description = "Duplicate email", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn update_user(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    payload: Result<Json<UpdateUserRequest>, JsonRejection>,
) -> Result<Json<UserResponse>, ApiError> {
    let Json(request) = payload.map_err(map_json_rejection)?;
    let name = validate_name(&request.name, "人员")?;
    let email = validate_email(&request.email)?;
    let phone = validate_phone(&request.phone)?;
    let role = validate_role(&request.role)?;
    let organization_id = resolve_organization_id(
        &state,
        normalize_optional_id(request.organization_id.as_deref()),
    )
    .await?;
    let provider_ids = validate_provider_ids(&state, &request.provider_ids).await?;
    let record = state
        .store
        .update_user(
            &id,
            &UpdateUserRecord {
                name,
                email,
                phone,
                role,
                organization_id,
                enabled: request.enabled,
                provider_ids,
            },
        )
        .await
        .map_err(map_storage_error)?
        .ok_or_else(|| ApiError::not_found("人员不存在"))?;
    state.reload_gateway_keys().await?;
    Ok(Json(to_response(&record)))
}

/// Delete a user. Applications owned by it keep existing with the owner cleared.
#[utoipa::path(
    delete,
    path = "/api/v1/users/{id}",
    tag = "users",
    params(("id" = String, Path, description = "User id")),
    responses(
        (status = 204, description = "User deleted"),
        (status = 404, description = "User not found", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn delete_user(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let deleted = state
        .store
        .delete_user(&id)
        .await
        .map_err(map_storage_error)?;
    if !deleted {
        return Err(ApiError::not_found("人员不存在"));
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

fn validate_email(raw: &str) -> Result<String, ApiError> {
    let email = raw.trim();
    if email.is_empty() {
        return Err(ApiError::validation("邮箱不能为空"));
    }
    if email.chars().count() > 128 {
        return Err(ApiError::validation("邮箱不能超过 128 个字符"));
    }
    if email.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(ApiError::validation("邮箱不能包含空白或控制字符"));
    }
    let mut parts = email.split('@');
    let local = parts.next().unwrap_or("");
    let domain = parts.next().unwrap_or("");
    if local.is_empty()
        || domain.is_empty()
        || parts.next().is_some()
        || !domain.contains('.')
        || domain.starts_with('.')
        || domain.ends_with('.')
    {
        return Err(ApiError::validation("邮箱格式不正确"));
    }
    Ok(email.to_owned())
}

fn validate_phone(raw: &str) -> Result<String, ApiError> {
    let phone = raw.trim();
    if phone.chars().count() > 32 {
        return Err(ApiError::validation("手机号不能超过 32 个字符"));
    }
    if phone.chars().any(char::is_control) {
        return Err(ApiError::validation("手机号不能包含控制字符"));
    }
    Ok(phone.to_owned())
}

fn validate_role(raw: &str) -> Result<String, ApiError> {
    let role = raw.trim();
    let role = if role.is_empty() { "成员" } else { role };
    if role.chars().count() > 32 {
        return Err(ApiError::validation("角色不能超过 32 个字符"));
    }
    if role.chars().any(char::is_control) {
        return Err(ApiError::validation("角色不能包含控制字符"));
    }
    Ok(role.to_owned())
}

fn to_response(record: &UserRecord) -> UserResponse {
    UserResponse {
        id: record.id.clone(),
        name: record.name.clone(),
        email: record.email.clone(),
        phone: record.phone.clone(),
        role: record.role.clone(),
        organization_id: record.organization_id.clone(),
        organization_name: record.organization_name.clone(),
        enabled: record.enabled,
        api_key_masked: record.api_key_masked.clone(),
        api_key: None,
        provider_ids: record.provider_ids.clone(),
        created_at: format_timestamp(record.created_at),
        updated_at: format_timestamp(record.updated_at),
    }
}
