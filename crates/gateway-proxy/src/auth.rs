//! Axum middleware enforcing bearer-token policies.

use std::sync::Arc;

use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use gateway_auth::{bearer_token, hash_gateway_key};

use crate::error::ApiError;
use crate::state::{AppState, GatewayAccess};

/// Require the configured admin bearer token on `/api/v1/*` routes.
pub async fn require_admin(
    State(state): State<Arc<AppState>>,
    request: Request,
    next: Next,
) -> Response {
    if state.admin_auth.is_authorized(request.headers()) {
        next.run(request).await
    } else {
        ApiError::unauthorized("管理员令牌无效或缺失").into_response()
    }
}

/// Require a generated directory API key on `/v1/*` routes and attach the
/// resolved provider scope to request extensions.
pub async fn require_gateway(
    State(state): State<Arc<AppState>>,
    mut request: Request,
    next: Next,
) -> Response {
    let Some(token) = bearer_token(request.headers()) else {
        return ApiError::unauthorized("Invalid or missing gateway API key.").into_response();
    };
    let key_hash = hash_gateway_key(token);
    let Some(provider_ids) = state.lookup_gateway_key(&key_hash).await else {
        return ApiError::unauthorized("Invalid or missing gateway API key.").into_response();
    };
    request
        .extensions_mut()
        .insert(GatewayAccess::scoped(provider_ids));
    next.run(request).await
}
