//! Fixture-driven adapter tests. All upstream calls target local wiremock
//! servers; no test ever contacts a real LLM provider.

use std::time::Duration;

use futures_util::StreamExt;
use gateway_core::crypto::SecretString;
use gateway_core::error::ProviderError;
use gateway_core::model::{ChatRequest, ProviderKind};
use gateway_providers::registry::ProviderRegistry;
use gateway_providers::{ByteStream, Provider, ProviderContext};
use serde_json::{Value, json};
use wiremock::matchers::{body_partial_json, header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

const OPENAI_RESPONSE: &str = include_str!("fixtures/openai/response.json");
const OPENAI_STREAM: &str = include_str!("fixtures/openai/stream.txt");
const OPENAI_ERROR: &str = include_str!("fixtures/openai/error.json");
const ANTHROPIC_RESPONSE: &str = include_str!("fixtures/anthropic/response.json");
const ANTHROPIC_STREAM: &str = include_str!("fixtures/anthropic/stream.txt");
const ANTHROPIC_ERROR: &str = include_str!("fixtures/anthropic/error.json");
const GEMINI_RESPONSE: &str = include_str!("fixtures/gemini/response.json");
const GEMINI_STREAM: &str = include_str!("fixtures/gemini/stream.txt");
const GEMINI_ERROR: &str = include_str!("fixtures/gemini/error.json");
const SECRET_MARKER: &str = "upstream-internal-secret-should-not-leak";

fn adapter(kind: ProviderKind) -> std::sync::Arc<dyn Provider> {
    ProviderRegistry::new()
        .expect("registry")
        .for_kind(kind)
        .expect("adapter registered")
}

fn context<'a>(base_url: &'a str, api_key: &'a SecretString) -> ProviderContext<'a> {
    ProviderContext {
        base_url,
        api_key,
        timeout: Duration::from_secs(5),
    }
}

fn chat_request(model: &str, body: Value, stream: bool) -> ChatRequest {
    ChatRequest {
        requested_model: "alias-model".to_owned(),
        upstream_model: model.to_owned(),
        stream,
        body,
    }
}

async fn collect_stream(mut stream: ByteStream) -> String {
    let mut bytes = Vec::new();
    while let Some(chunk) = stream.next().await {
        bytes.extend_from_slice(&chunk.expect("stream chunk"));
    }
    String::from_utf8(bytes).expect("utf8 stream")
}

#[tokio::test]
async fn openai_fixture_normal_response() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .and(header("authorization", "Bearer test-openai-key"))
        .and(body_partial_json(json!({
            "model": "demo-chat",
            "stream": false,
            "extra": "kept",
            "messages": [{"role": "user", "content": "Hello"}]
        })))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("content-type", "application/json")
                .set_body_raw(OPENAI_RESPONSE, "application/json"),
        )
        .expect(1)
        .mount(&server)
        .await;

    let key = SecretString::new("test-openai-key");
    let base_url = format!("{}/v1", server.uri());
    let response = adapter(ProviderKind::OpenAi)
        .chat_completion(
            &context(&base_url, &key),
            chat_request(
                "demo-chat",
                json!({
                    "model": "demo-chat",
                    "messages": [{"role": "user", "content": "Hello"}],
                    "extra": "kept"
                }),
                false,
            ),
        )
        .await
        .expect("completion succeeds");
    assert_eq!(response["id"], "chatcmpl-openai-fixture");
    assert_eq!(
        response["choices"][0]["message"]["content"],
        "Hello from OpenAI fixture"
    );
    assert_eq!(response["usage"]["total_tokens"], 14);
}

#[tokio::test]
async fn openai_fixture_streaming_passthrough() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .and(header("authorization", "Bearer test-openai-key"))
        .and(body_partial_json(
            json!({"model": "demo-chat", "stream": true}),
        ))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("content-type", "text/event-stream")
                .set_body_raw(OPENAI_STREAM, "text/event-stream"),
        )
        .expect(1)
        .mount(&server)
        .await;

    let key = SecretString::new("test-openai-key");
    let base_url = format!("{}/v1", server.uri());
    let stream = adapter(ProviderKind::OpenAi)
        .chat_completion_stream(
            &context(&base_url, &key),
            chat_request(
                "demo-chat",
                json!({"model": "demo-chat", "messages": [{"role": "user", "content": "Hi"}]}),
                true,
            ),
        )
        .await
        .expect("stream starts");
    let output = collect_stream(stream).await;
    assert!(output.contains("Hello"));
    assert!(output.contains(" stream"));
    assert!(output.contains("\"finish_reason\":\"stop\""));
    assert!(output.ends_with("data: [DONE]\n\n"));
}

#[tokio::test]
async fn openai_fixture_error_is_sanitized() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(500).set_body_raw(OPENAI_ERROR, "application/json"))
        .expect(1)
        .mount(&server)
        .await;

    let key = SecretString::new("test-openai-key");
    let base_url = format!("{}/v1", server.uri());
    let error = adapter(ProviderKind::OpenAi)
        .chat_completion(
            &context(&base_url, &key),
            chat_request(
                "demo-chat",
                json!({"model": "demo-chat", "messages": [{"role": "user", "content": "Hi"}]}),
                false,
            ),
        )
        .await
        .expect_err("upstream 500 must fail");
    assert_eq!(error, ProviderError::Upstream(500));
    assert!(!error.to_string().contains(SECRET_MARKER));
}

#[tokio::test]
async fn openai_connection_test_counts_models() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .and(header("authorization", "Bearer test-openai-key"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "object": "list",
            "data": [{"id": "a"}, {"id": "b"}, {"id": "c"}]
        })))
        .expect(1)
        .mount(&server)
        .await;

    let key = SecretString::new("test-openai-key");
    let base_url = format!("{}/v1", server.uri());
    let result = adapter(ProviderKind::OpenAiCompatible)
        .test_connection(&context(&base_url, &key))
        .await
        .expect("connection test");
    assert_eq!(result.model_count, Some(3));
    assert_eq!(result.models, vec!["a", "b", "c"]);
}

#[tokio::test]
async fn anthropic_connection_test_lists_models() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .and(header("x-api-key", "test-anthropic-key"))
        .and(header("anthropic-version", "2023-06-01"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [
                {"id": "claude-sonnet"},
                {"id": "claude-haiku"},
                {"id": "claude-sonnet"}
            ],
            "has_more": false
        })))
        .expect(1)
        .mount(&server)
        .await;

    let key = SecretString::new("test-anthropic-key");
    let result = adapter(ProviderKind::Anthropic)
        .test_connection(&context(&server.uri(), &key))
        .await
        .expect("connection test");
    assert_eq!(result.model_count, Some(3));
    assert_eq!(result.models, vec!["claude-sonnet", "claude-haiku"]);
}

#[tokio::test]
async fn gemini_connection_test_strips_models_prefix() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1beta/models"))
        .and(header("x-goog-api-key", "test-gemini-key"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "models": [
                {"name": "models/gemini-2.5-flash"},
                {"name": "models/gemini-2.5-pro"},
                {"name": ""}
            ]
        })))
        .expect(1)
        .mount(&server)
        .await;

    let key = SecretString::new("test-gemini-key");
    let result = adapter(ProviderKind::Gemini)
        .test_connection(&context(&server.uri(), &key))
        .await
        .expect("connection test");
    assert_eq!(result.model_count, Some(3));
    assert_eq!(result.models, vec!["gemini-2.5-flash", "gemini-2.5-pro"]);
}

#[tokio::test]
async fn anthropic_fixture_normal_response() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .and(header("x-api-key", "test-anthropic-key"))
        .and(header("anthropic-version", "2023-06-01"))
        .and(body_partial_json(json!({
            "model": "claude-upstream",
            "max_tokens": 256,
            "system": "Be brief.",
            "messages": [{"role": "user", "content": "Hi"}]
        })))
        .respond_with(
            ResponseTemplate::new(200).set_body_raw(ANTHROPIC_RESPONSE, "application/json"),
        )
        .expect(1)
        .mount(&server)
        .await;

    let key = SecretString::new("test-anthropic-key");
    let response = adapter(ProviderKind::Anthropic)
        .chat_completion(
            &context(&server.uri(), &key),
            chat_request(
                "claude-upstream",
                json!({
                    "model": "alias-model",
                    "messages": [
                        {"role": "system", "content": "Be brief."},
                        {"role": "user", "content": "Hi"}
                    ],
                    "max_tokens": 256
                }),
                false,
            ),
        )
        .await
        .expect("completion succeeds");
    assert_eq!(response["object"], "chat.completion");
    assert_eq!(response["model"], "alias-model");
    assert_eq!(
        response["choices"][0]["message"]["content"],
        "Hello from Anthropic fixture"
    );
    assert_eq!(response["choices"][0]["finish_reason"], "stop");
    assert_eq!(response["usage"]["prompt_tokens"], 11);
    assert_eq!(response["usage"]["completion_tokens"], 6);
    assert_eq!(response["usage"]["total_tokens"], 17);
}

#[tokio::test]
async fn anthropic_fixture_streaming_translation() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .and(header("x-api-key", "test-anthropic-key"))
        .and(body_partial_json(json!({
            "model": "claude-upstream",
            "stream": true,
            "max_tokens": 256
        })))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("content-type", "text/event-stream")
                .set_body_raw(ANTHROPIC_STREAM, "text/event-stream"),
        )
        .expect(1)
        .mount(&server)
        .await;

    let key = SecretString::new("test-anthropic-key");
    let stream = adapter(ProviderKind::Anthropic)
        .chat_completion_stream(
            &context(&server.uri(), &key),
            chat_request(
                "claude-upstream",
                json!({
                    "model": "alias-model",
                    "messages": [{"role": "user", "content": "Hi"}],
                    "max_tokens": 256
                }),
                true,
            ),
        )
        .await
        .expect("stream starts");
    let output = collect_stream(stream).await;
    assert!(output.contains("\"object\":\"chat.completion.chunk\""));
    assert!(output.contains("\"content\":\"Hello\""));
    assert!(output.contains("\"content\":\" stream\""));
    assert!(output.contains("\"finish_reason\":\"stop\""));
    assert!(output.contains("\"total_tokens\":21"));
    assert!(output.ends_with("data: [DONE]\n\n"));
    assert!(!output.contains("message_start"));
    assert!(!output.contains("content_block_delta"));
}

#[tokio::test]
async fn anthropic_fixture_error_is_sanitized() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(401).set_body_raw(ANTHROPIC_ERROR, "application/json"))
        .expect(1)
        .mount(&server)
        .await;

    let key = SecretString::new("test-anthropic-key");
    let error = adapter(ProviderKind::Anthropic)
        .chat_completion(
            &context(&server.uri(), &key),
            chat_request(
                "claude-upstream",
                json!({"messages": [{"role": "user", "content": "Hi"}]}),
                false,
            ),
        )
        .await
        .expect_err("upstream 401 must fail");
    assert_eq!(error, ProviderError::Authentication);
    assert!(!error.to_string().contains(SECRET_MARKER));
}

#[tokio::test]
async fn gemini_fixture_normal_response() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1beta/models/gemini-upstream:generateContent"))
        .and(header("x-goog-api-key", "test-gemini-key"))
        .and(body_partial_json(json!({
            "systemInstruction": {"parts": [{"text": "Be brief."}]},
            "contents": [
                {"role": "user", "parts": [{"text": "Hi"}]},
                {"role": "model", "parts": [{"text": "Hello"}]},
                {"role": "user", "parts": [{"text": "Again"}]}
            ],
            "generationConfig": {"maxOutputTokens": 128, "temperature": 0.4}
        })))
        .respond_with(ResponseTemplate::new(200).set_body_raw(GEMINI_RESPONSE, "application/json"))
        .expect(1)
        .mount(&server)
        .await;

    let key = SecretString::new("test-gemini-key");
    let response = adapter(ProviderKind::Gemini)
        .chat_completion(
            &context(&server.uri(), &key),
            chat_request(
                "gemini-upstream",
                json!({
                    "model": "alias-model",
                    "messages": [
                        {"role": "system", "content": "Be brief."},
                        {"role": "user", "content": "Hi"},
                        {"role": "assistant", "content": "Hello"},
                        {"role": "user", "content": "Again"}
                    ],
                    "max_tokens": 128,
                    "temperature": 0.4
                }),
                false,
            ),
        )
        .await
        .expect("completion succeeds");
    assert_eq!(response["model"], "alias-model");
    assert_eq!(
        response["choices"][0]["message"]["content"],
        "Hello from Gemini fixture"
    );
    assert_eq!(response["choices"][0]["finish_reason"], "stop");
    assert_eq!(response["usage"]["prompt_tokens"], 7);
    assert_eq!(response["usage"]["completion_tokens"], 4);
    assert_eq!(response["usage"]["total_tokens"], 11);
}

#[tokio::test]
async fn gemini_fixture_streaming_translation() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1beta/models/gemini-upstream:streamGenerateContent"))
        .and(query_param("alt", "sse"))
        .and(header("x-goog-api-key", "test-gemini-key"))
        .and(body_partial_json(json!({
            "contents": [{"role": "user", "parts": [{"text": "Hi"}]}]
        })))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("content-type", "text/event-stream")
                .set_body_raw(GEMINI_STREAM, "text/event-stream"),
        )
        .expect(1)
        .mount(&server)
        .await;

    let key = SecretString::new("test-gemini-key");
    let stream = adapter(ProviderKind::Gemini)
        .chat_completion_stream(
            &context(&server.uri(), &key),
            chat_request(
                "gemini-upstream",
                json!({"messages": [{"role": "user", "content": "Hi"}]}),
                true,
            ),
        )
        .await
        .expect("stream starts");
    let output = collect_stream(stream).await;
    assert!(output.contains("\"object\":\"chat.completion.chunk\""));
    assert!(output.contains("\"content\":\"Hello\""));
    assert!(output.contains("\"content\":\" stream\""));
    assert!(output.contains("\"finish_reason\":\"stop\""));
    assert!(output.contains("\"total_tokens\":9"));
    assert!(output.ends_with("data: [DONE]\n\n"));
}

#[tokio::test]
async fn gemini_fixture_error_is_sanitized() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1beta/models/gemini-upstream:generateContent"))
        .respond_with(ResponseTemplate::new(429).set_body_raw(GEMINI_ERROR, "application/json"))
        .expect(1)
        .mount(&server)
        .await;

    let key = SecretString::new("test-gemini-key");
    let error = adapter(ProviderKind::Gemini)
        .chat_completion(
            &context(&server.uri(), &key),
            chat_request(
                "gemini-upstream",
                json!({"messages": [{"role": "user", "content": "Hi"}]}),
                false,
            ),
        )
        .await
        .expect_err("upstream 429 must fail");
    assert_eq!(error, ProviderError::RateLimited);
    assert!(!error.to_string().contains(SECRET_MARKER));
}
