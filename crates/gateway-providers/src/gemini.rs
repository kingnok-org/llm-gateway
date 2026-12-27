//! Google Gemini `generateContent` adapter.
//!
//! Translates OpenAI-style text chat requests, responses and SSE streams to
//! Gemini's `v1beta` REST API. Tool/function calling and non-text content are
//! rejected with a sanitized `unsupported` error for now.

use async_trait::async_trait;
use bytes::Bytes;
use futures_util::StreamExt;
use gateway_core::error::ProviderError;
use gateway_core::model::ChatRequest;
use serde_json::{Map, Value, json};

use crate::common::{
    chunk_payload, completion_id, extract_text_content, gemini_root, map_reqwest_error, map_status,
    map_stream_error, read_json_response, reject_unsupported_fields, sse_frame, stop_sequences,
    unix_timestamp,
};
use crate::sse::{SseEvent, SseParser};
use crate::{ByteStream, ConnectionTest, Provider, ProviderContext};

/// Adapter for Google's Gemini generateContent REST API.
#[derive(Debug, Clone)]
pub struct GeminiProvider {
    client: reqwest::Client,
}

impl GeminiProvider {
    /// Create an adapter using the supplied HTTP client.
    pub fn new(client: reqwest::Client) -> Self {
        Self { client }
    }

    fn endpoint(&self, ctx: &ProviderContext<'_>, model: &str, stream: bool) -> String {
        let root = gemini_root(ctx.base_url);
        let model = model.trim().trim_start_matches("models/");
        let encoded = encode_path_segment(model);
        if stream {
            format!("{root}/v1beta/models/{encoded}:streamGenerateContent?alt=sse")
        } else {
            format!("{root}/v1beta/models/{encoded}:generateContent")
        }
    }

    async fn send(
        &self,
        ctx: &ProviderContext<'_>,
        request: &ChatRequest,
        stream: bool,
    ) -> Result<reqwest::Response, ProviderError> {
        let body = to_gemini_request(request)?;
        let url = self.endpoint(ctx, &request.upstream_model, stream);
        let mut builder = self
            .client
            .post(url)
            .timeout(ctx.timeout)
            .header(
                reqwest::header::ACCEPT,
                "application/json, text/event-stream",
            )
            .json(&body);
        if !ctx.api_key.is_empty() {
            builder = builder.header("x-goog-api-key", ctx.api_key.expose());
        }
        builder
            .send()
            .await
            .map_err(|error| map_reqwest_error(&error))
    }
}

#[async_trait]
impl Provider for GeminiProvider {
    fn name(&self) -> &'static str {
        "gemini"
    }

    async fn chat_completion(
        &self,
        ctx: &ProviderContext<'_>,
        request: ChatRequest,
    ) -> Result<Value, ProviderError> {
        let response = self.send(ctx, &request, false).await?;
        let body = read_json_response(response).await?;
        to_openai_response(&body, &request.requested_model)
    }

    async fn chat_completion_stream(
        &self,
        ctx: &ProviderContext<'_>,
        request: ChatRequest,
    ) -> Result<ByteStream, ProviderError> {
        let response = self.send(ctx, &request, true).await?;
        let status = response.status();
        if !status.is_success() {
            return Err(map_status(status));
        }
        let upstream = response.bytes_stream();
        let requested_model = request.requested_model;
        let stream: ByteStream = Box::pin(async_stream::try_stream! {
            let mut parser = SseParser::new();
            let mut translator = GeminiStreamTranslator::new(requested_model);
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
        let url = format!("{}/v1beta/models", gemini_root(ctx.base_url));
        let mut builder = self
            .client
            .get(url)
            .timeout(ctx.timeout)
            .header(reqwest::header::ACCEPT, "application/json");
        if !ctx.api_key.is_empty() {
            builder = builder.header("x-goog-api-key", ctx.api_key.expose());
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
        let (model_count, models) = match body.as_ref().and_then(|body| {
            crate::common::parse_models(body, "models", &["name", "id"], Some("models/"))
        }) {
            Some((count, models)) => (Some(count), models),
            None => (None, Vec::new()),
        };
        Ok(ConnectionTest {
            model_count,
            models,
        })
    }
}

/// Convert an OpenAI-style request into a Gemini `generateContent` body.
pub fn to_gemini_request(request: &ChatRequest) -> Result<Value, ProviderError> {
    let body = request.body.as_object().ok_or_else(|| {
        ProviderError::Unsupported("request body must be a JSON object".to_owned())
    })?;

    reject_unsupported_fields(
        body,
        &[
            ("tools", "is not supported by the Gemini adapter yet"),
            ("functions", "is not supported by the Gemini adapter yet"),
            ("tool_choice", "is not supported by the Gemini adapter yet"),
            (
                "function_call",
                "is not supported by the Gemini adapter yet",
            ),
            (
                "response_format",
                "is not supported by the Gemini adapter yet",
            ),
            ("logit_bias", "is not supported by the Gemini adapter yet"),
            ("logprobs", "is not supported by the Gemini adapter yet"),
            ("top_logprobs", "is not supported by the Gemini adapter yet"),
        ],
    )?;
    if body.get("n").and_then(Value::as_u64).is_some_and(|n| n > 1) {
        return Err(ProviderError::Unsupported(
            "`n` greater than 1 is not supported by the Gemini adapter".to_owned(),
        ));
    }

    let messages = body
        .get("messages")
        .and_then(Value::as_array)
        .ok_or_else(|| ProviderError::Unsupported("`messages` must be an array".to_owned()))?;

    let mut system_parts: Vec<String> = Vec::new();
    let mut contents: Vec<(String, String)> = Vec::new();
    for message in messages {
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
                let gemini_role = if role == "assistant" { "model" } else { "user" };
                if let Some((last_role, last_text)) = contents.last_mut()
                    && last_role == gemini_role
                {
                    last_text.push_str("\n\n");
                    last_text.push_str(&text);
                    continue;
                }
                contents.push((gemini_role.to_owned(), text));
            }
            "tool" | "function" => {
                return Err(ProviderError::Unsupported(
                    "`tool`/`function` messages are not supported by the Gemini adapter yet"
                        .to_owned(),
                ));
            }
            other => {
                return Err(ProviderError::Unsupported(format!(
                    "message role `{other}` is not supported by the Gemini adapter"
                )));
            }
        }
    }
    if contents.is_empty() {
        return Err(ProviderError::Unsupported(
            "at least one user or assistant message is required".to_owned(),
        ));
    }

    let mut out = Map::new();
    if !system_parts.is_empty() {
        out.insert(
            "systemInstruction".to_owned(),
            json!({"parts": [{"text": system_parts.join("\n\n")}]}),
        );
    }
    out.insert(
        "contents".to_owned(),
        Value::Array(
            contents
                .into_iter()
                .map(|(role, text)| json!({"role": role, "parts": [{"text": text}]}))
                .collect(),
        ),
    );

    let mut generation = Map::new();
    if let Some(value) = body.get("temperature").filter(|value| !value.is_null()) {
        generation.insert("temperature".to_owned(), value.clone());
    }
    if let Some(value) = body.get("top_p").filter(|value| !value.is_null()) {
        generation.insert("topP".to_owned(), value.clone());
    }
    if let Some(value) = body.get("top_k").filter(|value| !value.is_null()) {
        generation.insert("topK".to_owned(), value.clone());
    }
    if let Some(value) = body
        .get("max_completion_tokens")
        .or_else(|| body.get("max_tokens"))
        .filter(|value| !value.is_null())
    {
        generation.insert("maxOutputTokens".to_owned(), value.clone());
    }
    if let Some(stops) = stop_sequences(body) {
        generation.insert("stopSequences".to_owned(), json!(stops));
    }
    if let Some(value) = body
        .get("presence_penalty")
        .filter(|value| !value.is_null())
    {
        generation.insert("presencePenalty".to_owned(), value.clone());
    }
    if let Some(value) = body
        .get("frequency_penalty")
        .filter(|value| !value.is_null())
    {
        generation.insert("frequencyPenalty".to_owned(), value.clone());
    }
    if !generation.is_empty() {
        out.insert("generationConfig".to_owned(), Value::Object(generation));
    }
    Ok(Value::Object(out))
}

/// Convert a Gemini `generateContent` response into an OpenAI chat completion.
pub fn to_openai_response(response: &Value, requested_model: &str) -> Result<Value, ProviderError> {
    let candidate = response
        .get("candidates")
        .and_then(Value::as_array)
        .and_then(|candidates| candidates.first());
    let blocked = candidate.is_none()
        && response
            .get("promptFeedback")
            .and_then(|feedback| feedback.get("blockReason"))
            .is_some();
    if candidate.is_none() && !blocked {
        return Err(ProviderError::InvalidResponse);
    }

    let mut text = String::new();
    if let Some(candidate) = candidate
        && let Some(parts) = candidate
            .pointer("/content/parts")
            .and_then(Value::as_array)
    {
        for part in parts {
            if part.get("thought").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            if let Some(value) = part.get("text").and_then(Value::as_str) {
                text.push_str(value);
            }
        }
    }
    let finish_reason = if blocked {
        "content_filter"
    } else {
        map_finish_reason(
            candidate
                .and_then(|candidate| candidate.get("finishReason"))
                .and_then(Value::as_str),
        )
    };
    let (prompt_tokens, completion_tokens, total_tokens) = usage_from(response);
    Ok(json!({
        "id": completion_id(),
        "object": "chat.completion",
        "created": unix_timestamp(),
        "model": requested_model,
        "choices": [{
            "index": 0,
            "message": {"role": "assistant", "content": text},
            "finish_reason": finish_reason,
        }],
        "usage": {
            "prompt_tokens": prompt_tokens,
            "completion_tokens": completion_tokens,
            "total_tokens": total_tokens,
        },
    }))
}

fn usage_from(response: &Value) -> (u64, u64, u64) {
    let usage = response.get("usageMetadata");
    let prompt_tokens = usage
        .and_then(|value| value.get("promptTokenCount"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let completion_tokens = usage
        .and_then(|value| value.get("candidatesTokenCount"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let total_tokens = usage
        .and_then(|value| value.get("totalTokenCount"))
        .and_then(Value::as_u64)
        .unwrap_or(prompt_tokens + completion_tokens);
    (prompt_tokens, completion_tokens, total_tokens)
}

fn map_finish_reason(reason: Option<&str>) -> &'static str {
    match reason {
        Some("MAX_TOKENS") => "length",
        Some(
            "SAFETY" | "RECITATION" | "BLOCKLIST" | "PROHIBITED_CONTENT" | "SPII" | "IMAGE_SAFETY",
        ) => "content_filter",
        _ => "stop",
    }
}

fn encode_path_segment(value: &str) -> String {
    use std::fmt::Write as _;
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(char::from(byte));
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    encoded
}

/// Stateful translator from Gemini SSE payloads to OpenAI SSE frames.
#[derive(Debug)]
pub struct GeminiStreamTranslator {
    id: String,
    created: i64,
    requested_model: String,
    started: bool,
    done: bool,
    finish_reason: Option<&'static str>,
    prompt_tokens: Option<u64>,
    completion_tokens: Option<u64>,
    total_tokens: Option<u64>,
}

impl GeminiStreamTranslator {
    /// Create a translator for a response to `requested_model`.
    pub fn new(requested_model: String) -> Self {
        Self {
            id: completion_id(),
            created: unix_timestamp(),
            requested_model,
            started: false,
            done: false,
            finish_reason: None,
            prompt_tokens: None,
            completion_tokens: None,
            total_tokens: None,
        }
    }

    /// Translate one parsed SSE event into zero or more OpenAI SSE frames.
    pub fn translate(&mut self, event: &SseEvent) -> Result<Vec<String>, ProviderError> {
        if self.done {
            return Ok(Vec::new());
        }
        let data_text = event.data.trim();
        if data_text.is_empty() || data_text == "[DONE]" {
            return Ok(Vec::new());
        }
        let data: Value =
            serde_json::from_str(data_text).map_err(|_| ProviderError::InvalidResponse)?;
        if data.get("error").is_some() {
            return Err(ProviderError::Stream);
        }

        let mut frames = Vec::new();
        let candidate = data
            .get("candidates")
            .and_then(Value::as_array)
            .and_then(|candidates| candidates.first());
        let mut delta_text = String::new();
        if let Some(candidate) = candidate {
            if let Some(parts) = candidate
                .pointer("/content/parts")
                .and_then(Value::as_array)
            {
                for part in parts {
                    if part.get("thought").and_then(Value::as_bool) == Some(true) {
                        continue;
                    }
                    if let Some(text) = part.get("text").and_then(Value::as_str) {
                        delta_text.push_str(text);
                    }
                }
            }
            if let Some(reason) = candidate.get("finishReason").and_then(Value::as_str) {
                self.finish_reason = Some(map_finish_reason(Some(reason)));
            }
        }
        if data
            .get("promptFeedback")
            .and_then(|feedback| feedback.get("blockReason"))
            .is_some()
        {
            self.finish_reason = Some("content_filter");
        }

        if let Some(usage) = data.get("usageMetadata") {
            if let Some(value) = usage.get("promptTokenCount").and_then(Value::as_u64) {
                self.prompt_tokens = Some(value);
            }
            if let Some(value) = usage.get("candidatesTokenCount").and_then(Value::as_u64) {
                self.completion_tokens = Some(value);
            }
            if let Some(value) = usage.get("totalTokenCount").and_then(Value::as_u64) {
                self.total_tokens = Some(value);
            }
        }

        if !delta_text.is_empty() {
            self.ensure_started(&mut frames);
            frames.push(sse_frame(&chunk_payload(
                &self.id,
                self.created,
                &self.requested_model,
                json!({"content": delta_text}),
                None,
                None,
            )));
        }
        Ok(frames)
    }

    /// Emit the final chunk with usage and the `[DONE]` terminator.
    pub fn finalize(&mut self) -> Vec<String> {
        if self.done {
            return Vec::new();
        }
        let mut frames = Vec::new();
        self.ensure_started(&mut frames);
        let prompt_tokens = self.prompt_tokens.unwrap_or(0);
        let completion_tokens = self.completion_tokens.unwrap_or(0);
        let total_tokens = self
            .total_tokens
            .unwrap_or(prompt_tokens + completion_tokens);
        frames.push(sse_frame(&chunk_payload(
            &self.id,
            self.created,
            &self.requested_model,
            json!({}),
            Some(self.finish_reason.unwrap_or("stop")),
            Some(json!({
                "prompt_tokens": prompt_tokens,
                "completion_tokens": completion_tokens,
                "total_tokens": total_tokens,
            })),
        )));
        frames.push(crate::common::SSE_DONE.to_owned());
        self.done = true;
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use gateway_core::crypto::SecretString;

    fn request(body: Value) -> ChatRequest {
        ChatRequest {
            requested_model: "gemini-alias".to_owned(),
            upstream_model: "models/gemini-demo".to_owned(),
            stream: false,
            body,
        }
    }

    #[test]
    fn converts_requests_with_system_and_generation_config() {
        let body = to_gemini_request(&request(json!({
            "messages": [
                {"role": "system", "content": "Be concise."},
                {"role": "user", "content": "Hi"},
                {"role": "assistant", "content": "Hello"},
                {"role": "user", "content": "Again"},
                {"role": "user", "content": "More"}
            ],
            "max_tokens": 64,
            "temperature": 0.3,
            "top_p": 0.8,
            "stop": "END"
        })))
        .unwrap();
        assert_eq!(body["systemInstruction"]["parts"][0]["text"], "Be concise.");
        assert_eq!(body["contents"].as_array().unwrap().len(), 3);
        assert_eq!(body["contents"][0]["role"], "user");
        assert_eq!(body["contents"][0]["parts"][0]["text"], "Hi");
        assert_eq!(body["contents"][1]["role"], "model");
        assert_eq!(body["contents"][1]["parts"][0]["text"], "Hello");
        assert_eq!(body["contents"][2]["role"], "user");
        assert_eq!(body["contents"][2]["parts"][0]["text"], "Again\n\nMore");
        assert_eq!(body["generationConfig"]["maxOutputTokens"], 64);
        assert_eq!(body["generationConfig"]["topP"], 0.8);
        assert_eq!(body["generationConfig"]["stopSequences"], json!(["END"]));
    }

    #[test]
    fn rejects_tools_and_multiple_candidates() {
        let error = to_gemini_request(&request(json!({
            "messages": [{"role": "user", "content": "Hi"}],
            "tools": []
        })))
        .unwrap_err();
        assert!(matches!(error, ProviderError::Unsupported(_)));

        let error = to_gemini_request(&request(json!({
            "messages": [{"role": "user", "content": "Hi"}],
            "n": 2
        })))
        .unwrap_err();
        assert!(matches!(error, ProviderError::Unsupported(_)));
    }

    #[test]
    fn converts_non_streaming_response_and_skips_thought_parts() {
        let response = json!({
            "candidates": [{
                "content": {"role": "model", "parts": [
                    {"text": "thinking...", "thought": true},
                    {"text": "Hello"},
                    {"text": " world"}
                ]},
                "finishReason": "STOP"
            }],
            "usageMetadata": {"promptTokenCount": 5, "candidatesTokenCount": 3, "totalTokenCount": 8}
        });
        let converted = to_openai_response(&response, "gemini-alias").unwrap();
        assert_eq!(converted["model"], "gemini-alias");
        assert_eq!(converted["choices"][0]["message"]["content"], "Hello world");
        assert_eq!(converted["choices"][0]["finish_reason"], "stop");
        assert_eq!(converted["usage"]["total_tokens"], 8);
    }

    #[test]
    fn translator_emits_chunks_usage_and_done() {
        let mut translator = GeminiStreamTranslator::new("gemini-alias".to_owned());
        let mut frames = Vec::new();
        for data in [
            r#"{"candidates":[{"content":{"parts":[{"text":"Hel"}]}}]}"#,
            r#"{"candidates":[{"content":{"parts":[{"text":"lo"}]},"finishReason":"MAX_TOKENS"}],"usageMetadata":{"promptTokenCount":4,"candidatesTokenCount":2,"totalTokenCount":6}}"#,
        ] {
            let event = SseEvent {
                event: None,
                data: data.to_owned(),
            };
            frames.extend(translator.translate(&event).unwrap());
        }
        frames.extend(translator.finalize());
        assert_eq!(frames.len(), 5);
        let first_text: Value =
            serde_json::from_str(frames[1].trim_start_matches("data: ").trim()).unwrap();
        assert_eq!(first_text["choices"][0]["delta"]["content"], "Hel");
        let second_text: Value =
            serde_json::from_str(frames[2].trim_start_matches("data: ").trim()).unwrap();
        assert_eq!(second_text["choices"][0]["delta"]["content"], "lo");
        let last: Value =
            serde_json::from_str(frames[3].trim_start_matches("data: ").trim()).unwrap();
        assert_eq!(last["choices"][0]["finish_reason"], "length");
        assert_eq!(last["usage"]["total_tokens"], 6);
        assert_eq!(frames[4], "data: [DONE]\n\n");
    }

    #[test]
    fn endpoint_encodes_model() {
        let client = crate::registry::build_http_client().unwrap();
        let provider = GeminiProvider::new(client);
        let api_key = SecretString::new("test-key");
        let ctx = ProviderContext {
            base_url: "https://generativelanguage.googleapis.com/v1beta/",
            api_key: &api_key,
            timeout: std::time::Duration::from_secs(5),
        };
        assert_eq!(
            provider.endpoint(&ctx, "models/gemini demo", false),
            "https://generativelanguage.googleapis.com/v1beta/models/gemini%20demo:generateContent"
        );
    }
}
