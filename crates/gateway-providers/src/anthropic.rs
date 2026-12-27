//! Anthropic Messages API adapter.
//!
//! Translates OpenAI chat completions requests/responses and OpenAI SSE chunks
//! to and from Anthropic's `/v1/messages` format. Text conversations are fully
//! supported (including streaming); tool calling and multimodal content are
//! rejected explicitly with a sanitized `unsupported` error for now.

use async_trait::async_trait;
use bytes::Bytes;
use futures_util::StreamExt;
use gateway_core::error::ProviderError;
use gateway_core::model::ChatRequest;
use serde_json::{Map, Value, json};

use crate::common::{
    anthropic_root, chunk_payload, completion_id, extract_text_content, map_reqwest_error,
    map_status, map_stream_error, read_json_response, reject_unsupported_fields, sse_frame,
    stop_sequences, unix_timestamp,
};
use crate::sse::{SseEvent, SseParser};
use crate::{ByteStream, ConnectionTest, Provider, ProviderContext};

const ANTHROPIC_VERSION: &str = "2023-06-01";
const DEFAULT_MAX_TOKENS: u64 = 4096;

/// Adapter for Anthropic's Messages API.
#[derive(Debug, Clone)]
pub struct AnthropicProvider {
    client: reqwest::Client,
}

impl AnthropicProvider {
    /// Create an adapter using the supplied HTTP client.
    pub fn new(client: reqwest::Client) -> Self {
        Self { client }
    }

    async fn send_messages(
        &self,
        ctx: &ProviderContext<'_>,
        request: &ChatRequest,
    ) -> Result<reqwest::Response, ProviderError> {
        let body = to_anthropic_request(request)?;
        let url = format!("{}/v1/messages", anthropic_root(ctx.base_url));
        let mut builder = self
            .client
            .post(url)
            .timeout(ctx.timeout)
            .header("anthropic-version", ANTHROPIC_VERSION)
            .header(
                reqwest::header::ACCEPT,
                "application/json, text/event-stream",
            )
            .json(&body);
        if !ctx.api_key.is_empty() {
            builder = builder.header("x-api-key", ctx.api_key.expose());
        }
        builder
            .send()
            .await
            .map_err(|error| map_reqwest_error(&error))
    }
}

#[async_trait]
impl Provider for AnthropicProvider {
    fn name(&self) -> &'static str {
        "anthropic"
    }

    async fn chat_completion(
        &self,
        ctx: &ProviderContext<'_>,
        request: ChatRequest,
    ) -> Result<Value, ProviderError> {
        let response = self.send_messages(ctx, &request).await?;
        let body = read_json_response(response).await?;
        to_openai_response(&body, &request.requested_model)
    }

    async fn chat_completion_stream(
        &self,
        ctx: &ProviderContext<'_>,
        request: ChatRequest,
    ) -> Result<ByteStream, ProviderError> {
        let response = self.send_messages(ctx, &request).await?;
        let status = response.status();
        if !status.is_success() {
            return Err(map_status(status));
        }
        let upstream = response.bytes_stream();
        let requested_model = request.requested_model;
        let stream: ByteStream = Box::pin(async_stream::try_stream! {
            let mut parser = SseParser::new();
            let mut translator = AnthropicStreamTranslator::new(requested_model);
            let mut upstream = upstream;
            while let Some(item) = upstream.next().await {
                let chunk = item.map_err(|error| map_stream_error(&error))?;
                for event in parser.push(&chunk) {
                    for frame in translator.translate(&event)? {
                        yield Bytes::from(frame);
                    }
                }
            }
            for event in parser.finish() {
                for frame in translator.translate(&event)? {
                    yield Bytes::from(frame);
                }
            }
            for frame in translator.finalize() {
                yield Bytes::from(frame);
            }
        });
        Ok(stream)
    }

    async fn test_connection(
        &self,
        ctx: &ProviderContext<'_>,
    ) -> Result<ConnectionTest, ProviderError> {
        let url = format!("{}/v1/models", anthropic_root(ctx.base_url));
        let mut builder = self
            .client
            .get(url)
            .timeout(ctx.timeout)
            .header("anthropic-version", ANTHROPIC_VERSION)
            .header(reqwest::header::ACCEPT, "application/json");
        if !ctx.api_key.is_empty() {
            builder = builder.header("x-api-key", ctx.api_key.expose());
        }
        let response = builder
            .send()
            .await
            .map_err(|error| map_reqwest_error(&error))?;
        let status = response.status();
        if !status.is_success() {
            return Err(map_status(status));
        }
        let body = response.json::<Value>().await.ok();
        let (model_count, models) = match body
            .as_ref()
            .and_then(|body| crate::common::parse_models(body, "data", &["id"], None))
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

/// Convert an OpenAI-style chat completion request into an Anthropic request.
pub fn to_anthropic_request(request: &ChatRequest) -> Result<Value, ProviderError> {
    let body = request.body.as_object().ok_or_else(|| {
        ProviderError::Unsupported("request body must be a JSON object".to_owned())
    })?;

    reject_unsupported_fields(
        body,
        &[
            ("tools", "is not supported by the Anthropic adapter yet"),
            ("functions", "is not supported by the Anthropic adapter yet"),
            (
                "tool_choice",
                "is not supported by the Anthropic adapter yet",
            ),
            (
                "response_format",
                "is not supported by the Anthropic adapter yet",
            ),
            (
                "logit_bias",
                "is not supported by the Anthropic adapter yet",
            ),
            ("logprobs", "is not supported by the Anthropic adapter yet"),
            (
                "top_logprobs",
                "is not supported by the Anthropic adapter yet",
            ),
        ],
    )?;
    if body.get("n").and_then(Value::as_u64).is_some_and(|n| n > 1) {
        return Err(ProviderError::Unsupported(
            "`n` greater than 1 is not supported by the Anthropic adapter".to_owned(),
        ));
    }

    let messages_value = body
        .get("messages")
        .and_then(Value::as_array)
        .ok_or_else(|| ProviderError::Unsupported("`messages` must be an array".to_owned()))?;

    let mut system_parts: Vec<String> = Vec::new();
    let mut messages: Vec<(String, String)> = Vec::new();

    for message in messages_value {
        let role = message
            .get("role")
            .and_then(Value::as_str)
            .ok_or_else(|| ProviderError::Unsupported("every message needs a `role`".to_owned()))?;
        let content = message.get("content").ok_or_else(|| {
            ProviderError::Unsupported("every message needs `content`".to_owned())
        })?;
        let text = extract_text_content(content)?;
        match role {
            "system" | "developer" => system_parts.push(text),
            "user" | "assistant" => {
                if let Some((last_role, last_text)) = messages.last_mut()
                    && last_role == role
                {
                    last_text.push_str("\n\n");
                    last_text.push_str(&text);
                    continue;
                }
                messages.push((role.to_owned(), text));
            }
            "tool" | "function" => {
                return Err(ProviderError::Unsupported(
                    "`tool`/`function` messages are not supported by the Anthropic adapter yet"
                        .to_owned(),
                ));
            }
            other => {
                return Err(ProviderError::Unsupported(format!(
                    "message role `{other}` is not supported by the Anthropic adapter"
                )));
            }
        }
    }

    if messages.is_empty() {
        return Err(ProviderError::Unsupported(
            "at least one user or assistant message is required".to_owned(),
        ));
    }

    let mut out = Map::new();
    out.insert(
        "model".to_owned(),
        Value::String(request.upstream_model.clone()),
    );
    let max_tokens = body
        .get("max_completion_tokens")
        .or_else(|| body.get("max_tokens"))
        .and_then(Value::as_u64)
        .unwrap_or(DEFAULT_MAX_TOKENS);
    out.insert("max_tokens".to_owned(), json!(max_tokens));
    if !system_parts.is_empty() {
        out.insert(
            "system".to_owned(),
            Value::String(system_parts.join("\n\n")),
        );
    }
    out.insert(
        "messages".to_owned(),
        Value::Array(
            messages
                .into_iter()
                .map(|(role, content)| json!({"role": role, "content": content}))
                .collect(),
        ),
    );
    if let Some(temperature) = body.get("temperature").filter(|value| !value.is_null()) {
        out.insert("temperature".to_owned(), temperature.clone());
    }
    if let Some(top_p) = body.get("top_p").filter(|value| !value.is_null()) {
        out.insert("top_p".to_owned(), top_p.clone());
    }
    if let Some(stops) = stop_sequences(body) {
        out.insert("stop_sequences".to_owned(), json!(stops));
    }
    if request.stream {
        out.insert("stream".to_owned(), Value::Bool(true));
    }
    Ok(Value::Object(out))
}

/// Convert an Anthropic Messages response into an OpenAI chat completion.
pub fn to_openai_response(response: &Value, requested_model: &str) -> Result<Value, ProviderError> {
    let content = response
        .get("content")
        .and_then(Value::as_array)
        .ok_or(ProviderError::InvalidResponse)?;
    let mut text = String::new();
    for block in content {
        match block.get("type").and_then(Value::as_str) {
            Some("text") => text.push_str(
                block
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or_default(),
            ),
            // Extended thinking blocks are not part of the visible assistant message.
            Some("thinking" | "redacted_thinking") => {}
            Some(other) => {
                tracing::debug!(
                    block_type = other,
                    "ignoring unsupported Anthropic content block"
                );
            }
            None => {}
        }
    }

    let finish_reason = map_stop_reason(response.get("stop_reason").and_then(Value::as_str));
    let prompt_tokens = response
        .pointer("/usage/input_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let completion_tokens = response
        .pointer("/usage/output_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let id = response
        .get("id")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(completion_id);
    Ok(json!({
        "id": id,
        "object": "chat.completion",
        "created": response.get("created").and_then(Value::as_i64).unwrap_or_else(unix_timestamp),
        "model": requested_model,
        "choices": [{
            "index": 0,
            "message": {"role": "assistant", "content": text},
            "finish_reason": finish_reason,
        }],
        "usage": {
            "prompt_tokens": prompt_tokens,
            "completion_tokens": completion_tokens,
            "total_tokens": prompt_tokens + completion_tokens,
        },
    }))
}

fn map_stop_reason(stop_reason: Option<&str>) -> &'static str {
    match stop_reason {
        Some("max_tokens" | "model_context_window_exceeded") => "length",
        Some("tool_use") => "tool_calls",
        Some("refusal") => "content_filter",
        _ => "stop",
    }
}

/// Stateful translator from Anthropic SSE events to OpenAI SSE frames.
#[derive(Debug)]
pub struct AnthropicStreamTranslator {
    id: String,
    created: i64,
    requested_model: String,
    started: bool,
    done: bool,
    input_tokens: u64,
    output_tokens: u64,
    finish_reason: Option<&'static str>,
}

impl AnthropicStreamTranslator {
    /// Create a translator for a response to `requested_model`.
    pub fn new(requested_model: String) -> Self {
        Self {
            id: completion_id(),
            created: unix_timestamp(),
            requested_model,
            started: false,
            done: false,
            input_tokens: 0,
            output_tokens: 0,
            finish_reason: None,
        }
    }

    /// Translate one upstream event into zero or more OpenAI SSE frames.
    pub fn translate(&mut self, event: &SseEvent) -> Result<Vec<String>, ProviderError> {
        if self.done {
            return Ok(Vec::new());
        }
        let data: Value =
            serde_json::from_str(&event.data).map_err(|_| ProviderError::InvalidResponse)?;
        let kind = event
            .event
            .as_deref()
            .or_else(|| data.get("type").and_then(Value::as_str))
            .unwrap_or_default();

        let mut frames = Vec::new();
        match kind {
            "message_start" => {
                if let Some(id) = data.pointer("/message/id").and_then(Value::as_str) {
                    self.id = id.to_owned();
                }
                if let Some(tokens) = data
                    .pointer("/message/usage/input_tokens")
                    .and_then(Value::as_u64)
                {
                    self.input_tokens = tokens;
                }
                self.ensure_started(&mut frames);
            }
            "content_block_start" => {
                if data.pointer("/content_block/type").and_then(Value::as_str) == Some("tool_use") {
                    return Err(ProviderError::Unsupported(
                        "tool calls are not supported in streaming responses yet".to_owned(),
                    ));
                }
                self.ensure_started(&mut frames);
                if let Some(text) = data.pointer("/content_block/text").and_then(Value::as_str)
                    && !text.is_empty()
                {
                    self.push_delta(json!({"content": text}), &mut frames);
                }
            }
            "content_block_delta" => {
                self.ensure_started(&mut frames);
                if data.pointer("/delta/type").and_then(Value::as_str) == Some("input_json_delta") {
                    return Err(ProviderError::Unsupported(
                        "tool calls are not supported in streaming responses yet".to_owned(),
                    ));
                }
                if let Some(text) = data.pointer("/delta/text").and_then(Value::as_str)
                    && !text.is_empty()
                {
                    self.push_delta(json!({"content": text}), &mut frames);
                }
            }
            "message_delta" => {
                self.ensure_started(&mut frames);
                if let Some(reason) = data.pointer("/delta/stop_reason").and_then(Value::as_str) {
                    self.finish_reason = Some(map_stop_reason(Some(reason)));
                }
                if let Some(tokens) = data.pointer("/usage/output_tokens").and_then(Value::as_u64) {
                    self.output_tokens = tokens;
                }
            }
            "message_stop" => {
                self.ensure_started(&mut frames);
                self.push_final(&mut frames);
            }
            "error" => {
                return Err(ProviderError::Stream);
            }
            // ping, content_block_stop and unknown future events are ignored.
            _ => {}
        }
        Ok(frames)
    }

    /// Flush a final chunk and `[DONE]` if the upstream ended without
    /// `message_stop`.
    pub fn finalize(&mut self) -> Vec<String> {
        if self.done {
            return Vec::new();
        }
        let mut frames = Vec::new();
        self.ensure_started(&mut frames);
        self.push_final(&mut frames);
        frames
    }

    fn ensure_started(&mut self, frames: &mut Vec<String>) {
        if !self.started {
            self.started = true;
            frames.push(sse_frame(&chunk_payload(
                &self.id,
                self.created,
                &self.requested_model,
                json!({"role": "assistant", "content": ""}),
                None,
                None,
            )));
        }
    }

    fn push_delta(&self, delta: Value, frames: &mut Vec<String>) {
        frames.push(sse_frame(&chunk_payload(
            &self.id,
            self.created,
            &self.requested_model,
            delta,
            None,
            None,
        )));
    }

    fn push_final(&mut self, frames: &mut Vec<String>) {
        let usage = json!({
            "prompt_tokens": self.input_tokens,
            "completion_tokens": self.output_tokens,
            "total_tokens": self.input_tokens + self.output_tokens,
        });
        frames.push(sse_frame(&chunk_payload(
            &self.id,
            self.created,
            &self.requested_model,
            json!({}),
            Some(self.finish_reason.unwrap_or("stop")),
            Some(usage),
        )));
        frames.push(crate::common::SSE_DONE.to_owned());
        self.done = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gateway_core::crypto::SecretString;

    fn request(body: Value, stream: bool) -> ChatRequest {
        ChatRequest {
            requested_model: "alias-model".to_owned(),
            upstream_model: "claude-demo".to_owned(),
            stream,
            body,
        }
    }

    #[test]
    fn converts_messages_system_and_options() {
        let converted = to_anthropic_request(&request(
            json!({
                "model": "alias-model",
                "messages": [
                    {"role": "system", "content": "Be brief."},
                    {"role": "developer", "content": "Use JSON."},
                    {"role": "user", "content": [{"type": "text", "text": "Hi"}]},
                    {"role": "assistant", "content": "Hello"},
                    {"role": "user", "content": "Again"},
                    {"role": "user", "content": "More"}
                ],
                "max_tokens": 128,
                "temperature": 0.2,
                "stop": ["END", "STOP"]
            }),
            false,
        ))
        .unwrap();
        assert_eq!(converted["model"], "claude-demo");
        assert_eq!(converted["max_tokens"], 128);
        assert_eq!(converted["system"], "Be brief.\n\nUse JSON.");
        assert_eq!(converted["messages"].as_array().unwrap().len(), 3);
        assert_eq!(converted["messages"][2]["content"], "Again\n\nMore");
        assert_eq!(converted["stop_sequences"], json!(["END", "STOP"]));
        assert!(converted.get("stream").is_none());
        assert_eq!(converted["temperature"], 0.2);
    }

    #[test]
    fn defaults_max_tokens_and_sets_stream() {
        let converted = to_anthropic_request(&request(
            json!({"messages": [{"role": "user", "content": "Hi"}]}),
            true,
        ))
        .unwrap();
        assert_eq!(converted["max_tokens"], DEFAULT_MAX_TOKENS);
        assert_eq!(converted["stream"], true);
    }

    #[test]
    fn rejects_tools_and_images() {
        let tools = to_anthropic_request(&request(
            json!({"messages": [{"role": "user", "content": "Hi"}], "tools": [{"type": "function"}]}),
            false,
        ))
        .unwrap_err();
        assert!(matches!(tools, ProviderError::Unsupported(_)));

        let image = to_anthropic_request(&request(
            json!({"messages": [{"role": "user", "content": [{"type": "image_url", "image_url": {"url": "https://example.com/a.png"}}]}]}),
            false,
        ))
        .unwrap_err();
        assert!(matches!(image, ProviderError::Unsupported(_)));
    }

    #[test]
    fn converts_non_streaming_response() {
        let upstream = json!({
            "id": "msg_demo",
            "type": "message",
            "role": "assistant",
            "model": "claude-demo",
            "content": [{"type": "text", "text": "Hello "}, {"type": "text", "text": "world"}],
            "stop_reason": "max_tokens",
            "usage": {"input_tokens": 12, "output_tokens": 7}
        });
        let converted = to_openai_response(&upstream, "alias-model").unwrap();
        assert_eq!(converted["id"], "msg_demo");
        assert_eq!(converted["object"], "chat.completion");
        assert_eq!(converted["model"], "alias-model");
        assert_eq!(converted["choices"][0]["message"]["content"], "Hello world");
        assert_eq!(converted["choices"][0]["finish_reason"], "length");
        assert_eq!(converted["usage"]["total_tokens"], 19);
    }

    #[test]
    fn translator_emits_openai_chunks_with_usage_and_done() {
        let mut translator = AnthropicStreamTranslator::new("alias-model".to_owned());
        let mut frames = Vec::new();
        for raw in [
            r#"{"event":"message_start","data":"{\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",\"usage\":{\"input_tokens\":10}}}"}"#,
            r#"{"event":"content_block_start","data":"{\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}"}"#,
            r#"{"event":"content_block_delta","data":"{\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Hel\"}}"}"#,
            r#"{"event":"content_block_delta","data":"{\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"lo\"}}"}"#,
            r#"{"event":"message_delta","data":"{\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":2}}"}"#,
            r#"{"event":"message_stop","data":"{\"type\":\"message_stop\"}"}"#,
        ] {
            let event: SseEvent = serde_json::from_str(raw).unwrap();
            frames.extend(translator.translate(&event).unwrap());
        }
        assert!(translator.finalize().is_empty());
        assert_eq!(frames.len(), 5);
        let first: Value =
            serde_json::from_str(frames[0].trim_start_matches("data: ").trim()).unwrap();
        assert_eq!(first["choices"][0]["delta"]["role"], "assistant");
        let first_text: Value =
            serde_json::from_str(frames[1].trim_start_matches("data: ").trim()).unwrap();
        assert_eq!(first_text["choices"][0]["delta"]["content"], "Hel");
        let second_text: Value =
            serde_json::from_str(frames[2].trim_start_matches("data: ").trim()).unwrap();
        assert_eq!(second_text["choices"][0]["delta"]["content"], "lo");
        let last: Value =
            serde_json::from_str(frames[3].trim_start_matches("data: ").trim()).unwrap();
        assert_eq!(last["choices"][0]["finish_reason"], "stop");
        assert_eq!(last["usage"]["total_tokens"], 12);
        assert_eq!(frames[4], "data: [DONE]\n\n");
    }

    #[test]
    fn request_helpers_work_without_tools() {
        let request = request(
            json!({"messages": [{"role": "user", "content": "ping"}]}),
            false,
        );
        let converted = to_anthropic_request(&request).unwrap();
        assert_eq!(converted["messages"][0]["role"], "user");
        let api_key = SecretString::new("unused");
        assert_eq!(api_key.expose(), "unused");
    }
}
