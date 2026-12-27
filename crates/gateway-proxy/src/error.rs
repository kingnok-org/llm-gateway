//! Mapping of internal errors to sanitized OpenAI-compatible HTTP responses.

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use gateway_core::error::{A2aError, AppError, ErrorEnvelope, McpError, ProviderError};

/// Local newtype so `gateway-proxy` can implement `IntoResponse` for the
/// domain error defined in `gateway-core` (Rust orphan rule).
#[derive(Debug)]
pub struct ApiError(pub AppError);

impl ApiError {
    /// 400 validation error.
    pub fn validation(message: impl Into<String>) -> Self {
        Self(AppError::Validation(message.into()))
    }

    /// 404 resource error.
    pub fn not_found(message: impl Into<String>) -> Self {
        Self(AppError::NotFound(message.into()))
    }

    /// 401 authentication error.
    pub fn unauthorized(message: impl Into<String>) -> Self {
        Self(AppError::Unauthorized(message.into()))
    }

    /// 500 internal error. Details are logged, never returned to clients.
    pub fn internal(message: impl Into<String>) -> Self {
        Self(AppError::Internal(message.into()))
    }

    /// HTTP status for this error.
    pub fn status_code(&self) -> StatusCode {
        status_code(&self.0)
    }

    /// Build the public OpenAI-compatible error envelope.
    ///
    /// Internal and storage error details are replaced with a generic message;
    /// upstream bodies are never present in [`ProviderError`] in the first place.
    pub fn envelope(&self) -> ErrorEnvelope {
        envelope(&self.0)
    }
}

impl From<AppError> for ApiError {
    fn from(value: AppError) -> Self {
        Self(value)
    }
}

impl From<ProviderError> for ApiError {
    fn from(value: ProviderError) -> Self {
        Self(AppError::Provider(value))
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        match &self.0 {
            AppError::Internal(detail) | AppError::Storage(detail) => {
                tracing::error!(error = %detail, "request failed with an internal error");
            }
            AppError::Provider(error) => {
                tracing::warn!(error = %error, "upstream provider request failed");
            }
            AppError::Mcp(error) => {
                tracing::warn!(error = %error, "upstream MCP server request failed");
            }
            AppError::A2a(error) => {
                tracing::warn!(error = %error, "upstream A2A agent request failed");
            }
            _ => {}
        }
        let status = self.status_code();
        (status, Json(self.envelope())).into_response()
    }
}

fn status_code(error: &AppError) -> StatusCode {
    match error {
        AppError::Validation(_) => StatusCode::BAD_REQUEST,
        AppError::NotFound(_) | AppError::ModelNotFound(_) => StatusCode::NOT_FOUND,
        AppError::Conflict(_) => StatusCode::CONFLICT,
        AppError::PayloadTooLarge(_) => StatusCode::PAYLOAD_TOO_LARGE,
        AppError::Unauthorized(_) => StatusCode::UNAUTHORIZED,
        AppError::Provider(provider_error) => match provider_error {
            ProviderError::Authentication
            | ProviderError::Upstream(_)
            | ProviderError::Network
            | ProviderError::InvalidResponse
            | ProviderError::Stream => StatusCode::BAD_GATEWAY,
            ProviderError::RateLimited => StatusCode::TOO_MANY_REQUESTS,
            ProviderError::BadRequest | ProviderError::Unsupported(_) => StatusCode::BAD_REQUEST,
            ProviderError::Timeout => StatusCode::GATEWAY_TIMEOUT,
        },
        AppError::Mcp(mcp_error) => match mcp_error {
            McpError::Authentication
            | McpError::Upstream(_)
            | McpError::Network
            | McpError::InvalidResponse
            | McpError::Rpc => StatusCode::BAD_GATEWAY,
            McpError::RateLimited => StatusCode::TOO_MANY_REQUESTS,
            McpError::BadRequest | McpError::Unsupported(_) => StatusCode::BAD_REQUEST,
            McpError::Timeout => StatusCode::GATEWAY_TIMEOUT,
        },
        AppError::A2a(a2a_error) => match a2a_error {
            A2aError::Authentication
            | A2aError::Upstream(_)
            | A2aError::Network
            | A2aError::InvalidResponse
            | A2aError::Rpc => StatusCode::BAD_GATEWAY,
            A2aError::RateLimited => StatusCode::TOO_MANY_REQUESTS,
            A2aError::BadRequest => StatusCode::BAD_REQUEST,
            A2aError::Timeout => StatusCode::GATEWAY_TIMEOUT,
        },
        AppError::Storage(_) | AppError::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

fn envelope(error: &AppError) -> ErrorEnvelope {
    match error {
        AppError::Validation(message) => ErrorEnvelope::new(
            message.clone(),
            "invalid_request_error",
            "invalid_request",
            None,
        ),
        AppError::NotFound(message) => {
            ErrorEnvelope::new(message.clone(), "invalid_request_error", "not_found", None)
        }
        AppError::ModelNotFound(model) => ErrorEnvelope::new(
            format!("The model `{model}` does not exist or is not available."),
            "invalid_request_error",
            "model_not_found",
            Some("model".to_owned()),
        ),
        AppError::Conflict(message) => {
            ErrorEnvelope::new(message.clone(), "invalid_request_error", "conflict", None)
        }
        AppError::PayloadTooLarge(message) => ErrorEnvelope::new(
            message.clone(),
            "invalid_request_error",
            "request_too_large",
            None,
        ),
        AppError::Unauthorized(message) => ErrorEnvelope::new(
            message.clone(),
            "authentication_error",
            "invalid_api_key",
            None,
        ),
        AppError::Provider(provider_error) => envelope_for_provider(provider_error),
        AppError::Mcp(mcp_error) => envelope_for_mcp(mcp_error),
        AppError::A2a(a2a_error) => envelope_for_a2a(a2a_error),
        AppError::Storage(_) | AppError::Internal(_) => ErrorEnvelope::new(
            "Internal server error.",
            "api_error",
            "internal_error",
            None,
        ),
    }
}

fn envelope_for_provider(error: &ProviderError) -> ErrorEnvelope {
    match error {
        ProviderError::Authentication => ErrorEnvelope::new(
            "Upstream provider authentication failed.",
            "api_error",
            "upstream_authentication_error",
            None,
        ),
        ProviderError::RateLimited => ErrorEnvelope::new(
            "Upstream provider rate limit exceeded.",
            "rate_limit_error",
            "upstream_rate_limited",
            None,
        ),
        ProviderError::BadRequest => ErrorEnvelope::new(
            "Upstream provider rejected the request.",
            "invalid_request_error",
            "upstream_bad_request",
            None,
        ),
        ProviderError::Upstream(_) => ErrorEnvelope::new(
            "Upstream provider returned an error.",
            "api_error",
            "upstream_error",
            None,
        ),
        ProviderError::Timeout => ErrorEnvelope::new(
            "Upstream provider timed out.",
            "timeout_error",
            "upstream_timeout",
            None,
        ),
        ProviderError::Network => ErrorEnvelope::new(
            "Upstream provider is unreachable.",
            "api_error",
            "upstream_unreachable",
            None,
        ),
        ProviderError::InvalidResponse => ErrorEnvelope::new(
            "Upstream provider returned an invalid response.",
            "api_error",
            "upstream_invalid_response",
            None,
        ),
        ProviderError::Unsupported(feature) => ErrorEnvelope::new(
            format!("Unsupported request feature: {feature}."),
            "invalid_request_error",
            "unsupported_feature",
            None,
        ),
        ProviderError::Stream => ErrorEnvelope::new(
            "Upstream provider stream failed.",
            "api_error",
            "upstream_stream_error",
            None,
        ),
    }
}

fn envelope_for_mcp(error: &McpError) -> ErrorEnvelope {
    match error {
        McpError::Authentication => ErrorEnvelope::new(
            "Upstream MCP server authentication failed.",
            "api_error",
            "upstream_authentication_error",
            None,
        ),
        McpError::RateLimited => ErrorEnvelope::new(
            "Upstream MCP server rate limit exceeded.",
            "rate_limit_error",
            "upstream_rate_limited",
            None,
        ),
        McpError::BadRequest => ErrorEnvelope::new(
            "Upstream MCP server rejected the request.",
            "invalid_request_error",
            "upstream_bad_request",
            None,
        ),
        McpError::Upstream(_) => ErrorEnvelope::new(
            "Upstream MCP server returned an error.",
            "api_error",
            "upstream_error",
            None,
        ),
        McpError::Timeout => ErrorEnvelope::new(
            "Upstream MCP server timed out.",
            "timeout_error",
            "upstream_timeout",
            None,
        ),
        McpError::Network => ErrorEnvelope::new(
            "Upstream MCP server is unreachable.",
            "api_error",
            "upstream_unreachable",
            None,
        ),
        McpError::InvalidResponse => ErrorEnvelope::new(
            "Upstream MCP server returned an invalid response.",
            "api_error",
            "upstream_invalid_response",
            None,
        ),
        McpError::Rpc => ErrorEnvelope::new(
            "Upstream MCP server returned an MCP error.",
            "api_error",
            "upstream_mcp_error",
            None,
        ),
        McpError::Unsupported(feature) => ErrorEnvelope::new(
            format!("Unsupported MCP feature: {feature}."),
            "invalid_request_error",
            "unsupported_feature",
            None,
        ),
    }
}

/// Short, sanitized Chinese description used by the admin MCP test endpoint.
pub fn describe_mcp_error_zh(error: &McpError) -> &'static str {
    match error {
        McpError::Authentication => "连接失败：MCP 服务鉴权失败，请检查访问令牌",
        McpError::RateLimited => "连接失败：MCP 服务限流，请稍后重试",
        McpError::BadRequest => "连接失败：MCP 服务拒绝了请求，请检查 MCP URL 与配置",
        McpError::Upstream(_) => "连接失败：MCP 服务返回错误，请检查服务状态",
        McpError::Timeout => "连接失败：MCP 服务请求超时",
        McpError::Network => "连接失败：无法连接 MCP 服务，请检查 URL 或网络",
        McpError::InvalidResponse => "连接失败：MCP 服务返回了无法解析的响应，请检查 URL",
        McpError::Rpc => "连接失败：MCP 服务返回了协议错误",
        McpError::Unsupported(_) => "连接失败：MCP 服务使用了暂不支持的协议特性",
    }
}

/// Convert an Axum JSON extractor rejection into our sanitized error shape.
pub fn map_json_rejection(rejection: JsonRejection) -> ApiError {
    if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
        ApiError::from(AppError::PayloadTooLarge(
            "Request body is too large.".to_owned(),
        ))
    } else {
        let detail = rejection.body_text();
        tracing::debug!(detail = %detail, "rejected invalid JSON request body");
        ApiError::validation("Invalid JSON request body.")
    }
}

/// Short, sanitized Chinese description used by the admin MCP tool test endpoint.
pub fn describe_mcp_call_error_zh(error: &McpError) -> &'static str {
    match error {
        McpError::Authentication => "调用失败：MCP 服务鉴权失败，请检查访问令牌",
        McpError::RateLimited => "调用失败：MCP 服务限流，请稍后重试",
        McpError::BadRequest => "调用失败：MCP 服务拒绝了请求，请检查工具参数",
        McpError::Upstream(_) => "调用失败：MCP 服务返回错误，请检查服务状态",
        McpError::Timeout => "调用失败：MCP 服务请求超时",
        McpError::Network => "调用失败：无法连接 MCP 服务，请检查 URL 或网络",
        McpError::InvalidResponse => "调用失败：MCP 服务返回了无法解析的响应，请检查 URL",
        McpError::Rpc => "调用失败：MCP 服务返回了协议错误",
        McpError::Unsupported(_) => "调用失败：MCP 服务使用了暂不支持的协议特性",
    }
}

fn envelope_for_a2a(error: &A2aError) -> ErrorEnvelope {
    match error {
        A2aError::Authentication => ErrorEnvelope::new(
            "Upstream A2A agent authentication failed.",
            "api_error",
            "upstream_authentication_error",
            None,
        ),
        A2aError::RateLimited => ErrorEnvelope::new(
            "Upstream A2A agent rate limit exceeded.",
            "rate_limit_error",
            "upstream_rate_limited",
            None,
        ),
        A2aError::BadRequest => ErrorEnvelope::new(
            "Upstream A2A agent rejected the request.",
            "invalid_request_error",
            "upstream_bad_request",
            None,
        ),
        A2aError::Upstream(_) => ErrorEnvelope::new(
            "Upstream A2A agent returned an error.",
            "api_error",
            "upstream_error",
            None,
        ),
        A2aError::Timeout => ErrorEnvelope::new(
            "Upstream A2A agent timed out.",
            "timeout_error",
            "upstream_timeout",
            None,
        ),
        A2aError::Network => ErrorEnvelope::new(
            "Upstream A2A agent is unreachable.",
            "api_error",
            "upstream_unreachable",
            None,
        ),
        A2aError::InvalidResponse => ErrorEnvelope::new(
            "Upstream A2A agent returned an invalid response.",
            "api_error",
            "upstream_invalid_response",
            None,
        ),
        A2aError::Rpc => ErrorEnvelope::new(
            "Upstream A2A agent returned a JSON-RPC error.",
            "api_error",
            "upstream_a2a_error",
            None,
        ),
    }
}

/// Short, sanitized Chinese description used by the admin A2A agent call
/// test endpoint.
pub fn describe_a2a_call_error_zh(error: &A2aError) -> &'static str {
    match error {
        A2aError::Authentication => "调用失败：A2A Agent 鉴权失败",
        A2aError::RateLimited => "调用失败：A2A Agent 限流，请稍后重试",
        A2aError::BadRequest => "调用失败：A2A Agent 拒绝了请求，请检查消息内容或 Agent 端点",
        A2aError::Upstream(_) => "调用失败：A2A Agent 返回错误，请检查 Agent 状态",
        A2aError::Timeout => "调用失败：A2A Agent 请求超时",
        A2aError::Network => "调用失败：无法连接 A2A Agent，请检查端点 URL 或网络",
        A2aError::InvalidResponse => "调用失败：A2A Agent 返回了无法解析的响应",
        A2aError::Rpc => "调用失败：A2A Agent 返回了 JSON-RPC 错误",
    }
}

/// Short, sanitized Chinese description used by the admin connectivity test.
pub fn describe_provider_error_zh(error: &ProviderError) -> &'static str {
    match error {
        ProviderError::Authentication => "连接失败：上游鉴权失败，请检查 API Key",
        ProviderError::RateLimited => "连接失败：上游限流，请稍后重试",
        ProviderError::BadRequest => "连接失败：上游拒绝了测试请求，请检查 Base URL 与模型配置",
        ProviderError::Upstream(_) => "连接失败：上游返回错误，请检查服务状态",
        ProviderError::Timeout => "连接失败：上游请求超时",
        ProviderError::Network => "连接失败：无法连接上游服务，请检查 Base URL 或网络",
        ProviderError::InvalidResponse => "连接失败：上游返回了无法解析的响应，请检查 Base URL",
        ProviderError::Unsupported(_) => "连接失败：上游不支持该请求或配置有误",
        ProviderError::Stream => "连接失败：上游流式响应异常",
    }
}
