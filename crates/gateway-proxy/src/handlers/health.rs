//! Health and OpenAPI endpoints.

use axum::Json;
use axum::response::IntoResponse;

use crate::dto::HealthResponse;
use crate::openapi;

/// Liveness probe.
#[utoipa::path(
    get,
    path = "/healthz",
    tag = "system",
    responses(
        (status = 200, description = "Service is alive", body = HealthResponse)
    )
)]
pub async fn health() -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok".to_owned(),
        name: "ai-gateway".to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
    })
}

/// Serve the generated OpenAPI document.
pub async fn openapi_json() -> impl IntoResponse {
    (
        [(
            axum::http::header::CONTENT_TYPE,
            "application/json; charset=utf-8",
        )],
        openapi::openapi_json(),
    )
}
