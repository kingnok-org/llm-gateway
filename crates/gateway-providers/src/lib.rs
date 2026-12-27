//! Upstream provider adapters and registry.
//!
//! Every provider family is implemented as a module behind the [`Provider`]
//! trait. HTTP handlers only ask the [`ProviderRegistry`] for an adapter by
//! [`gateway_core::model::ProviderKind`]; adding a provider means adding a
//! module and registering it, never editing a handler.

#![warn(missing_docs)]

pub mod anthropic;
pub mod common;
pub mod gemini;
pub mod openai;
pub mod registry;
pub mod sse;

use std::pin::Pin;
use std::time::Duration;

use async_trait::async_trait;
use bytes::Bytes;
use futures_core::Stream;
use gateway_core::crypto::SecretString;
use gateway_core::error::ProviderError;
use gateway_core::model::ChatRequest;
use serde_json::Value;

pub use registry::ProviderRegistry;

/// Boxed SSE-compatible byte stream returned by streaming adapters.
pub type ByteStream = Pin<Box<dyn Stream<Item = Result<Bytes, ProviderError>> + Send + 'static>>;

/// Per-request context passed to an adapter.
#[derive(Debug)]
pub struct ProviderContext<'a> {
    /// Provider base URL, already normalized (no trailing slash).
    pub base_url: &'a str,
    /// Decrypted upstream API key. Empty when the upstream needs no auth.
    pub api_key: &'a SecretString,
    /// Upstream request timeout.
    pub timeout: Duration,
}

/// Result of a lightweight connectivity check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionTest {
    /// Number of models reported by the upstream, when available.
    pub model_count: Option<usize>,
    /// Deduplicated model names reported by the upstream, when available.
    pub models: Vec<String>,
}

/// Adapter for one upstream wire protocol.
#[async_trait]
pub trait Provider: Send + Sync {
    /// Stable adapter name used in logs.
    fn name(&self) -> &'static str;

    /// Forward a non-streaming chat completion and return an OpenAI-compatible
    /// JSON response body.
    async fn chat_completion(
        &self,
        ctx: &ProviderContext<'_>,
        request: ChatRequest,
    ) -> Result<Value, ProviderError>;

    /// Forward a streaming chat completion. Returned bytes are OpenAI-style
    /// SSE frames (`data: {...}\n\n`, terminated by `data: [DONE]\n\n`).
    async fn chat_completion_stream(
        &self,
        ctx: &ProviderContext<'_>,
        request: ChatRequest,
    ) -> Result<ByteStream, ProviderError>;

    /// Probe the upstream API (usually its model listing endpoint).
    async fn test_connection(
        &self,
        ctx: &ProviderContext<'_>,
    ) -> Result<ConnectionTest, ProviderError>;
}
