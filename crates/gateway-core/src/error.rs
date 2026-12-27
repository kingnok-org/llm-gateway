//! Error types shared across the gateway.

use serde::Serialize;
use thiserror::Error;
use utoipa::ToSchema;

/// Errors returned by upstream provider adapters.
///
/// These errors are deliberately coarse: they never carry the raw upstream
/// response body, so internal details can not leak to gateway clients.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ProviderError {
    /// Upstream rejected the configured credentials.
    #[error("upstream authentication failed")]
    Authentication,
    /// Upstream rate limit was exceeded.
    #[error("upstream rate limit exceeded")]
    RateLimited,
    /// Upstream rejected the request payload.
    #[error("upstream rejected the request")]
    BadRequest,
    /// Upstream returned a server error with the given HTTP status.
    #[error("upstream returned HTTP {0}")]
    Upstream(u16),
    /// Upstream request timed out.
    #[error("upstream request timed out")]
    Timeout,
    /// Upstream could not be reached.
    #[error("upstream is unreachable")]
    Network,
    /// Upstream returned a response the adapter could not understand.
    #[error("upstream returned an invalid response")]
    InvalidResponse,
    /// The request uses a feature the adapter does not support yet.
    #[error("unsupported request feature: {0}")]
    Unsupported(String),
    /// A stream failed after the response had already started.
    #[error("upstream stream failed")]
    Stream,
}

/// Errors returned by the MCP client when talking to a registered MCP server.
///
/// Like [`ProviderError`], these deliberately never carry the raw upstream
/// response body or the internal URL so details can not leak to clients.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum McpError {
    /// Upstream MCP server rejected the configured bearer token.
    #[error("MCP upstream authentication failed")]
    Authentication,
    /// Upstream MCP server rate limit was exceeded.
    #[error("MCP upstream rate limit exceeded")]
    RateLimited,
    /// Upstream MCP server rejected the request payload.
    #[error("MCP upstream rejected the request")]
    BadRequest,
    /// Upstream MCP server returned a server error with the given HTTP status.
    #[error("MCP upstream returned HTTP {0}")]
    Upstream(u16),
    /// Upstream MCP server request timed out.
    #[error("MCP upstream request timed out")]
    Timeout,
    /// Upstream MCP server could not be reached.
    #[error("MCP upstream is unreachable")]
    Network,
    /// Upstream MCP server returned an invalid HTTP or JSON-RPC response.
    #[error("MCP upstream returned an invalid response")]
    InvalidResponse,
    /// Upstream MCP server returned a JSON-RPC error object.
    #[error("MCP upstream returned a JSON-RPC error")]
    Rpc,
    /// The request uses a feature the MCP gateway does not support yet.
    #[error("unsupported MCP feature: {0}")]
    Unsupported(String),
}

/// Errors returned by the A2A client when invoking a registered external
/// agent.
///
/// Like [`McpError`], these deliberately never carry the raw upstream
/// response body or the internal URL so details can not leak to clients.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum A2aError {
    /// Agent rejected the configured credentials.
    #[error("A2A upstream authentication failed")]
    Authentication,
    /// Agent rate limit was exceeded.
    #[error("A2A upstream rate limit exceeded")]
    RateLimited,
    /// Agent rejected the request payload.
    #[error("A2A upstream rejected the request")]
    BadRequest,
    /// Agent returned an error with the given HTTP status.
    #[error("A2A upstream returned HTTP {0}")]
    Upstream(u16),
    /// Agent request timed out.
    #[error("A2A upstream request timed out")]
    Timeout,
    /// Agent could not be reached.
    #[error("A2A upstream is unreachable")]
    Network,
    /// Agent returned an invalid HTTP or JSON-RPC response.
    #[error("A2A upstream returned an invalid response")]
    InvalidResponse,
    /// Agent returned a JSON-RPC error object.
    #[error("A2A upstream returned a JSON-RPC error")]
    Rpc,
}

/// Top-level application error.
#[derive(Debug, Error)]
pub enum AppError {
    /// Request validation failed.
    #[error("{0}")]
    Validation(String),
    /// A resource was not found.
    #[error("{0}")]
    NotFound(String),
    /// The requested model has no enabled provider route.
    #[error("model `{0}` does not exist or is not available")]
    ModelNotFound(String),
    /// A resource conflicts with existing data.
    #[error("{0}")]
    Conflict(String),
    /// The request body exceeds the configured size limit.
    #[error("{0}")]
    PayloadTooLarge(String),
    /// Authentication is missing or invalid.
    #[error("{0}")]
    Unauthorized(String),
    /// An upstream provider call failed.
    #[error(transparent)]
    Provider(#[from] ProviderError),
    /// An upstream MCP server call failed.
    #[error(transparent)]
    Mcp(#[from] McpError),
    /// An upstream A2A agent call failed.
    #[error(transparent)]
    A2a(#[from] A2aError),
    /// Persistent storage failed.
    #[error("storage error: {0}")]
    Storage(String),
    /// An unexpected internal error occurred.
    #[error("internal error: {0}")]
    Internal(String),
}

/// OpenAI-compatible error envelope.
#[derive(Debug, Serialize, ToSchema)]
pub struct ErrorEnvelope {
    /// Error details.
    pub error: ErrorBody,
}

/// OpenAI-compatible error payload.
#[derive(Debug, Serialize, ToSchema)]
pub struct ErrorBody {
    /// Human readable, sanitized error message.
    pub message: String,
    /// OpenAI error type, e.g. `invalid_request_error`.
    #[serde(rename = "type")]
    pub error_type: String,
    /// Machine readable error code.
    pub code: String,
    /// Optional parameter related to the error.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub param: Option<String>,
}

impl ErrorEnvelope {
    /// Build an error envelope from its parts.
    pub fn new(
        message: impl Into<String>,
        error_type: impl Into<String>,
        code: impl Into<String>,
        param: Option<String>,
    ) -> Self {
        Self {
            error: ErrorBody {
                message: message.into(),
                error_type: error_type.into(),
                code: code.into(),
                param,
            },
        }
    }
}
