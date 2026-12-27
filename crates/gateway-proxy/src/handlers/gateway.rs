//! OpenAI-compatible data plane: `/v1/models` and `/v1/chat/completions`.

use std::convert::Infallible;
use std::sync::Arc;

use axum::Json;
use axum::body::Body;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Extension, State};
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use bytes::Bytes;
use futures_util::StreamExt;
use gateway_core::error::ProviderError;
use gateway_core::model::ChatRequest;
use gateway_providers::ByteStream;
use gateway_providers::registry::ProviderRegistry;
use serde_json::Value;

use crate::dto::{ModelListResponse, ModelObject};
use crate::error::{ApiError, map_json_rejection};
use crate::state::{AppState, GatewayAccess};

/// List every model advertised by enabled providers.
///
/// When two providers advertise the same model name, the first enabled one
/// (newest first) owns it for both listing and routing.
#[utoipa::path(
    get,
    path = "/v1/models",
    tag = "gateway",
    responses(
        (status = 200, description = "Available models", body = ModelListResponse),
        (status = 401, description = "Missing or invalid gateway API key", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn list_models(
    State(state): State<Arc<AppState>>,
    Extension(access): Extension<GatewayAccess>,
) -> Json<ModelListResponse> {
    let providers = state.list_provider_configs().await;
    let mut seen = std::collections::HashSet::new();
    let mut data = Vec::new();
    for provider in providers
        .into_iter()
        .filter(|provider| provider.enabled && access.allows_provider(&provider.id))
    {
        for model in &provider.models {
            if seen.insert(model.clone()) {
                data.push(ModelObject {
                    id: model.clone(),
                    object: "model".to_owned(),
                    created: provider.created_at.timestamp(),
                    owned_by: provider.name.clone(),
                });
            }
        }
    }
    Json(ModelListResponse {
        object: "list".to_owned(),
        data,
    })
}

/// OpenAI-compatible chat completions proxy.
///
/// The gateway validates the request envelope, resolves the requested model to
/// an enabled provider, and delegates to the provider adapter resolved from the
/// registry. Streaming requests are returned as zero-buffer SSE; mid-stream
/// upstream failures are converted into a sanitized SSE error chunk followed
/// by `data: [DONE]`.
#[utoipa::path(
    post,
    path = "/v1/chat/completions",
    tag = "gateway",
    request_body(
        content = Value,
        description = "OpenAI-compatible chat completion request",
        example = json!({
            "model": "deepseek-chat",
            "messages": [{"role": "user", "content": "Hello"}],
            "stream": false
        })
    ),
    responses(
        (status = 200, description = "OpenAI-compatible completion JSON, or SSE stream when `stream` is true", body = Value),
        (status = 400, description = "Validation or unsupported feature error", body = gateway_core::error::ErrorEnvelope),
        (status = 401, description = "Missing or invalid gateway API key", body = gateway_core::error::ErrorEnvelope),
        (status = 404, description = "Model is not routed to any enabled provider", body = gateway_core::error::ErrorEnvelope),
        (status = 429, description = "Upstream rate limit exceeded", body = gateway_core::error::ErrorEnvelope),
        (status = 502, description = "Upstream provider failure", body = gateway_core::error::ErrorEnvelope),
        (status = 504, description = "Upstream provider timeout", body = gateway_core::error::ErrorEnvelope)
    )
)]
pub async fn chat_completions(
    State(state): State<Arc<AppState>>,
    Extension(access): Extension<GatewayAccess>,
    payload: Result<Json<Value>, JsonRejection>,
) -> Result<Response, ApiError> {
    let Json(body) = payload.map_err(map_json_rejection)?;
    let object = body
        .as_object()
        .ok_or_else(|| ApiError::validation("Request body must be a JSON object."))?;
    let model = object
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|model| !model.is_empty())
        .ok_or_else(|| ApiError::validation("Missing required string field: model."))?;
    if !object.get("messages").is_some_and(Value::is_array) {
        return Err(ApiError::validation(
            "Missing required array field: messages.",
        ));
    }
    let stream = match object.get("stream") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(_) => {
            return Err(ApiError::validation("Field `stream` must be a boolean."));
        }
    };

    let (provider, adapter) = state.resolve_route(model, &access).await?;
    let ctx =
        ProviderRegistry::context(&provider.base_url, &provider.api_key, provider.timeout_secs);
    let request = ChatRequest {
        requested_model: model.to_owned(),
        upstream_model: model.to_owned(),
        stream,
        body,
    };

    if stream {
        let upstream = match adapter.chat_completion_stream(&ctx, request).await {
            Ok(stream) => stream,
            Err(error) => return Err(error.into()),
        };
        let mut response = Response::new(sanitized_stream_body(upstream));
        let headers = response.headers_mut();
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/event-stream; charset=utf-8"),
        );
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
        headers.insert("x-accel-buffering", HeaderValue::from_static("no"));
        Ok(response)
    } else {
        let completion = adapter.chat_completion(&ctx, request).await?;
        if !completion.is_object() {
            return Err(ApiError::from(ProviderError::InvalidResponse));
        }
        Ok(Json(completion).into_response())
    }
}

/// Wrap an upstream stream so any post-header error becomes a sanitized SSE
/// error event followed by `[DONE]`, instead of a raw truncated response.
fn sanitized_stream_body(stream: ByteStream) -> Body {
    let body_stream = async_stream::stream! {
        let mut stream = stream;
        while let Some(item) = stream.next().await {
            match item {
                Ok(bytes) => yield Ok::<Bytes, Infallible>(bytes),
                Err(error) => {
                    tracing::warn!(error = %error, "upstream stream failed after response started");
                    let envelope = ApiError::from(error).envelope();
                    if let Ok(payload) = serde_json::to_string(&envelope) {
                        yield Ok(Bytes::from(format!("data: {payload}\n\n")));
                    }
                    yield Ok(Bytes::from_static(b"data: [DONE]\n\n"));
                    break;
                }
            }
        }
    };
    Body::from_stream(body_stream)
}
