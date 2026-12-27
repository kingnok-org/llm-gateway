//! OpenAI-compatible provider adapter.
//!
//! Handles `openai`, `openai_compatible` and `ollama` provider kinds: they all
//! speak `POST {base}/chat/completions` and `GET {base}/models`. Requests are
//! forwarded close to zero-copy; SSE bodies are streamed through untouched.

use async_trait::async_trait;
use futures_util::StreamExt;
use gateway_core::error::ProviderError;
use gateway_core::model::ChatRequest;
use serde_json::Value;

use crate::common::{
    map_reqwest_error, map_stream_error, normalize_base, parse_models, read_json_response,
};
use crate::{ByteStream, ConnectionTest, Provider, ProviderContext};

/// Adapter for OpenAI and OpenAI-compatible APIs.
#[derive(Debug, Clone)]
pub struct OpenAiProvider {
    client: reqwest::Client,
}

impl OpenAiProvider {
    /// Create an adapter using the supplied HTTP client.
    pub fn new(client: reqwest::Client) -> Self {
        Self { client }
    }

    fn prepare_body(&self, request: &ChatRequest, stream: bool) -> Result<Value, ProviderError> {
        let mut body = request.body.clone();
        let object = body.as_object_mut().ok_or_else(|| {
            ProviderError::Unsupported("request body must be a JSON object".to_owned())
        })?;
        object.insert(
            "model".to_owned(),
            Value::String(request.upstream_model.clone()),
        );
        object.insert("stream".to_owned(), Value::Bool(stream));
        Ok(body)
    }

    async fn send_chat(
        &self,
        ctx: &ProviderContext<'_>,
        request: &ChatRequest,
        stream: bool,
    ) -> Result<reqwest::Response, ProviderError> {
        let url = format!("{}/chat/completions", normalize_base(ctx.base_url));
        let body = self.prepare_body(request, stream)?;
        let mut builder = self
            .client
            .post(url)
            .timeout(ctx.timeout)
            .json(&body)
            .header(
                reqwest::header::ACCEPT,
                "application/json, text/event-stream",
            );
        if !ctx.api_key.is_empty() {
            builder = builder.bearer_auth(ctx.api_key.expose());
        }
        builder
            .send()
            .await
            .map_err(|error| map_reqwest_error(&error))
    }
}

#[async_trait]
impl Provider for OpenAiProvider {
    fn name(&self) -> &'static str {
        "openai-compatible"
    }

    async fn chat_completion(
        &self,
        ctx: &ProviderContext<'_>,
        request: ChatRequest,
    ) -> Result<Value, ProviderError> {
        let response = self.send_chat(ctx, &request, false).await?;
        read_json_response(response).await
    }

    async fn chat_completion_stream(
        &self,
        ctx: &ProviderContext<'_>,
        request: ChatRequest,
    ) -> Result<ByteStream, ProviderError> {
        let response = self.send_chat(ctx, &request, true).await?;
        let status = response.status();
        if !status.is_success() {
            return Err(crate::common::map_status(status));
        }
        let stream = response
            .bytes_stream()
            .map(|item| item.map_err(|error| map_stream_error(&error)));
        Ok(Box::pin(stream))
    }

    async fn test_connection(
        &self,
        ctx: &ProviderContext<'_>,
    ) -> Result<ConnectionTest, ProviderError> {
        let url = format!("{}/models", normalize_base(ctx.base_url));
        let mut builder = self
            .client
            .get(url)
            .timeout(ctx.timeout)
            .header(reqwest::header::ACCEPT, "application/json");
        if !ctx.api_key.is_empty() {
            builder = builder.bearer_auth(ctx.api_key.expose());
        }
        let response = builder
            .send()
            .await
            .map_err(|error| map_reqwest_error(&error))?;
        let status = response.status();
        if !status.is_success() {
            return Err(crate::common::map_status(status));
        }
        let body = response.json::<Value>().await.ok();
        let (model_count, models) = match body
            .as_ref()
            .and_then(|body| parse_models(body, "data", &["id"], None))
        {
            Some((count, models)) => (Some(count), models),
            None => (None, Vec::new()),
        };
        Ok(ConnectionTest {
            model_count,
            models,
        })
    }
}
