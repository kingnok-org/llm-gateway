//! A2A JSON-RPC client: test-invoke a registered external agent with a text
//! message and extract its textual reply.

use std::time::Duration;

use gateway_core::error::A2aError;
use reqwest::StatusCode;
use reqwest::header::{ACCEPT, CONTENT_TYPE};
use serde_json::{Value, json};
use uuid::Uuid;

/// Maximum accepted upstream response body size (4 MiB).
const MAX_RESPONSE_BYTES: usize = 4 * 1024 * 1024;
/// Maximum number of characters kept in the extracted reply text.
const MAX_REPLY_CHARS: usize = 64 * 1024;

/// Per-agent invocation settings.
#[derive(Debug, Clone)]
pub struct A2aInvokeContext<'a> {
    /// Agent base URL from the registered agent card (already validated).
    pub url: &'a str,
    /// Per-request timeout.
    pub timeout: Duration,
}

/// Result of a successful A2A agent invocation.
#[derive(Debug, Clone)]
pub struct A2aInvokeResult {
    /// Raw A2A task or message object returned as the JSON-RPC `result`.
    pub result: Value,
    /// Text reply extracted from task artifacts or message parts.
    pub reply: Option<String>,
    /// Task state when the response reported `status.state`.
    pub state: Option<String>,
}

/// HTTP client for invoking registered A2A agents.
#[derive(Debug, Clone)]
pub struct A2aClient {
    client: reqwest::Client,
}

impl A2aClient {
    /// Build a client with redirects disabled (to keep SSRF validation sound).
    pub fn new() -> Result<Self, A2aError> {
        let client = reqwest::Client::builder()
            .user_agent(concat!("ai-gateway/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(10))
            .pool_idle_timeout(Duration::from_secs(90))
            // Redirects could bypass SSRF validation of registered agent URLs.
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| A2aError::Network)?;
        Ok(Self { client })
    }

    /// Send a text message to an A2A agent and return its task/message result.
    ///
    /// Requests are attempted against the `python_a2a` compatible
    /// `tasks/send` endpoints first, then the A2A specification `message/send`
    /// method at the agent base URL (both `kind` and legacy `type` part
    /// discriminators).
    pub async fn invoke(
        &self,
        ctx: &A2aInvokeContext<'_>,
        message: &str,
    ) -> Result<A2aInvokeResult, A2aError> {
        let base = ctx.url.trim().trim_end_matches('/');
        if base.is_empty() {
            return Err(A2aError::BadRequest);
        }
        if base.ends_with("/tasks/send") || base.ends_with("/a2a/tasks/send") {
            let payload = legacy_tasks_send_payload(message);
            return match self.post(ctx, base, &payload).await {
                Ok(body) => {
                    let value: Value =
                        serde_json::from_slice(&body).map_err(|_| A2aError::InvalidResponse)?;
                    let result = decode_result(&value)?;
                    Ok(build_result(result))
                }
                Err(failure) => Err(failure.error),
            };
        }
        let attempts = build_attempts(base, message);
        let total = attempts.len();
        let mut last_error = A2aError::InvalidResponse;
        for (index, attempt) in attempts.iter().enumerate() {
            let has_next = index + 1 < total;
            match self.post(ctx, &attempt.url, &attempt.payload).await {
                Ok(body) => {
                    let Ok(value) = serde_json::from_slice::<Value>(&body) else {
                        last_error = A2aError::InvalidResponse;
                        if has_next {
                            continue;
                        }
                        return Err(last_error);
                    };
                    match decode_result(&value) {
                        Ok(result) => return Ok(build_result(result)),
                        Err(A2aError::Rpc) if has_next && is_retryable_rpc_error(&value) => {
                            last_error = A2aError::Rpc;
                        }
                        Err(error) => return Err(error),
                    }
                }
                Err(failure) if failure.retryable && has_next => {
                    last_error = failure.error;
                }
                Err(failure) => return Err(failure.error),
            }
        }
        Err(last_error)
    }

    async fn post(
        &self,
        ctx: &A2aInvokeContext<'_>,
        url: &str,
        payload: &Value,
    ) -> Result<Vec<u8>, PostFailure> {
        let response = self
            .client
            .post(url)
            .timeout(ctx.timeout)
            .header(CONTENT_TYPE, "application/json")
            .header(ACCEPT, "application/json")
            .json(payload)
            .send()
            .await
            .map_err(|error| PostFailure {
                error: map_reqwest_error(&error),
                retryable: false,
            })?;

        let status = response.status();
        if !status.is_success() {
            return Err(PostFailure {
                error: map_status(status),
                retryable: matches!(status.as_u16(), 400 | 404 | 405 | 422),
            });
        }
        if let Some(length) = response.content_length()
            && length > MAX_RESPONSE_BYTES as u64
        {
            return Err(PostFailure {
                error: A2aError::InvalidResponse,
                retryable: false,
            });
        }
        let bytes = response.bytes().await.map_err(|error| PostFailure {
            error: map_reqwest_error(&error),
            retryable: false,
        })?;
        if bytes.len() > MAX_RESPONSE_BYTES {
            return Err(PostFailure {
                error: A2aError::InvalidResponse,
                retryable: false,
            });
        }
        Ok(bytes.to_vec())
    }
}

struct Attempt {
    url: String,
    payload: Value,
}

struct PostFailure {
    error: A2aError,
    retryable: bool,
}

fn legacy_tasks_send_payload(message: &str) -> Value {
    let task_id = Uuid::new_v4().to_string();
    let session_id = Uuid::new_v4().to_string();
    json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tasks/send",
        "params": {
            "id": task_id,
            "sessionId": session_id,
            "message": {
                "role": "user",
                "content": { "type": "text", "text": message }
            }
        }
    })
}

fn build_attempts(base: &str, message: &str) -> Vec<Attempt> {
    let legacy_tasks_send = legacy_tasks_send_payload(message);
    let message_id = Uuid::new_v4().to_string();
    let google_message_send = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "message/send",
        "params": {
            "message": {
                "role": "user",
                "parts": [{ "kind": "text", "text": message }],
                "messageId": message_id,
                "kind": "message"
            }
        }
    });
    let legacy_message_send = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "message/send",
        "params": {
            "message": {
                "role": "user",
                "parts": [{ "type": "text", "text": message }],
                "messageId": message_id
            }
        }
    });

    vec![
        Attempt {
            url: format!("{base}/tasks/send"),
            payload: legacy_tasks_send.clone(),
        },
        Attempt {
            url: format!("{base}/a2a/tasks/send"),
            payload: legacy_tasks_send,
        },
        Attempt {
            url: base.to_owned(),
            payload: google_message_send,
        },
        Attempt {
            url: base.to_owned(),
            payload: legacy_message_send,
        },
    ]
}

fn decode_result(value: &Value) -> Result<Value, A2aError> {
    let object = value.as_object().ok_or(A2aError::InvalidResponse)?;
    if object.get("error").is_some_and(|error| !error.is_null()) {
        return Err(A2aError::Rpc);
    }
    if let Some(result) = object.get("result") {
        if result.is_object() {
            return Ok(result.clone());
        }
        return Err(A2aError::InvalidResponse);
    }
    if object.contains_key("jsonrpc") {
        return Err(A2aError::InvalidResponse);
    }
    // Some agents respond with the bare task/message object.
    Ok(value.clone())
}

fn is_retryable_rpc_error(value: &Value) -> bool {
    value
        .get("error")
        .and_then(|error| error.get("code"))
        .and_then(Value::as_i64)
        .is_some_and(|code| matches!(code, -32601 | -32602))
}

fn build_result(result: Value) -> A2aInvokeResult {
    let state = extract_state(&result);
    let reply = extract_reply(&result);
    A2aInvokeResult {
        result,
        reply,
        state,
    }
}

fn extract_state(result: &Value) -> Option<String> {
    let object = result.as_object()?;
    let state = object
        .get("status")
        .and_then(|status| {
            status
                .get("state")
                .and_then(Value::as_str)
                .or_else(|| status.as_str())
        })
        .or_else(|| object.get("state").and_then(Value::as_str))?;
    let trimmed = state.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.chars().take(64).collect())
}

fn extract_reply(result: &Value) -> Option<String> {
    let object = result.as_object()?;
    let mut chunks: Vec<String> = Vec::new();

    if let Some(artifacts) = object.get("artifacts").and_then(Value::as_array) {
        for artifact in artifacts {
            collect_message_text(artifact, &mut chunks);
        }
    }

    if chunks.is_empty()
        && let Some(message) = object
            .get("status")
            .and_then(|status| status.get("message"))
    {
        collect_message_text(message, &mut chunks);
    }

    // `python_a2a` tasks echo the incoming user message in `message`; only use
    // that field when it is an agent-authored message.
    if chunks.is_empty()
        && let Some(message) = object.get("message")
        && is_agent_role(message)
    {
        collect_message_text(message, &mut chunks);
    }

    // Bare Message result (an agent reply without a task envelope).
    if chunks.is_empty() && (object.contains_key("parts") || object.contains_key("content")) {
        collect_message_text(result, &mut chunks);
    }

    let joined = chunks
        .iter()
        .map(|chunk| chunk.trim())
        .filter(|chunk| !chunk.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    if joined.is_empty() {
        return None;
    }
    Some(truncate_chars(&joined, MAX_REPLY_CHARS))
}

fn is_agent_role(value: &Value) -> bool {
    value
        .get("role")
        .and_then(Value::as_str)
        .is_some_and(|role| role.eq_ignore_ascii_case("agent"))
}

fn collect_message_text(value: &Value, chunks: &mut Vec<String>) {
    let Some(object) = value.as_object() else {
        if let Some(items) = value.as_array() {
            for item in items {
                collect_part_text(item, chunks);
            }
        }
        return;
    };
    if let Some(parts) = object.get("parts").and_then(Value::as_array) {
        for part in parts {
            collect_part_text(part, chunks);
        }
    }
    if let Some(content) = object.get("content") {
        collect_content_text(content, chunks);
    }
    if !object.contains_key("parts")
        && !object.contains_key("content")
        && let Some(text) = object.get("text").and_then(Value::as_str)
    {
        chunks.push(text.to_owned());
    }
}

fn collect_part_text(part: &Value, chunks: &mut Vec<String>) {
    let Some(object) = part.as_object() else {
        return;
    };
    let kind = object
        .get("kind")
        .and_then(Value::as_str)
        .or_else(|| object.get("type").and_then(Value::as_str));
    if kind.is_some_and(|kind| !kind.eq_ignore_ascii_case("text")) {
        return;
    }
    if let Some(text) = object.get("text").and_then(Value::as_str) {
        chunks.push(text.to_owned());
    }
}

fn collect_content_text(content: &Value, chunks: &mut Vec<String>) {
    let Some(object) = content.as_object() else {
        if let Some(text) = content.as_str() {
            chunks.push(text.to_owned());
        }
        return;
    };
    let kind = object
        .get("kind")
        .and_then(Value::as_str)
        .or_else(|| object.get("type").and_then(Value::as_str));
    if kind.is_some_and(|kind| !kind.eq_ignore_ascii_case("text")) {
        return;
    }
    if let Some(text) = object.get("text").and_then(Value::as_str) {
        chunks.push(text.to_owned());
    }
}

fn truncate_chars(value: &str, max_chars: usize) -> String {
    if value.chars().count() <= max_chars {
        return value.to_owned();
    }
    let mut truncated: String = value.chars().take(max_chars).collect();
    truncated.push_str("\n...（回复内容过长，已截断）");
    truncated
}

fn map_status(status: StatusCode) -> A2aError {
    match status.as_u16() {
        401 | 403 => A2aError::Authentication,
        408 | 504 => A2aError::Timeout,
        429 => A2aError::RateLimited,
        400..=499 => A2aError::BadRequest,
        code => A2aError::Upstream(code),
    }
}

fn map_reqwest_error(error: &reqwest::Error) -> A2aError {
    if error.is_timeout() {
        A2aError::Timeout
    } else if error.is_decode() {
        A2aError::InvalidResponse
    } else {
        A2aError::Network
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_artifacts_from_python_a2a_and_google_task_shapes() {
        let python_a2a = json!({
            "id": "task-1",
            "status": { "state": "completed" },
            "message": {
                "role": "user",
                "parts": [{ "type": "text", "text": "echoed user prompt" }]
            },
            "artifacts": [{
                "parts": [
                    { "type": "text", "text": "1 + 2 = 3" },
                    { "type": "data", "data": { "ignored": true } }
                ]
            }]
        });
        assert_eq!(
            extract_reply(&python_a2a).as_deref(),
            Some("1 + 2 = 3"),
            "artifacts win over the echoed user message"
        );
        assert_eq!(extract_state(&python_a2a).as_deref(), Some("completed"));

        let google = json!({
            "kind": "task",
            "status": { "state": "completed" },
            "artifacts": [{
                "artifactId": "a1",
                "parts": [{ "kind": "text", "text": "hello" }]
            }]
        });
        assert_eq!(extract_reply(&google).as_deref(), Some("hello"));
    }

    #[test]
    fn falls_back_to_status_message_and_bare_message() {
        let status_message = json!({
            "status": {
                "state": "failed",
                "message": {
                    "role": "agent",
                    "content": { "type": "text", "text": "执行失败: boom" }
                }
            }
        });
        assert_eq!(
            extract_reply(&status_message).as_deref(),
            Some("执行失败: boom")
        );
        assert_eq!(extract_state(&status_message).as_deref(), Some("failed"));

        let bare = json!({
            "role": "agent",
            "parts": [{ "kind": "text", "text": "direct reply" }]
        });
        assert_eq!(extract_reply(&bare).as_deref(), Some("direct reply"));

        let echoed_only = json!({
            "message": {
                "role": "user",
                "parts": [{ "type": "text", "text": "user prompt" }]
            }
        });
        assert_eq!(extract_reply(&echoed_only), None);
    }

    #[test]
    fn decodes_jsonrpc_errors_and_bare_results() {
        let rpc_error = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "error": { "code": -32603, "message": "secret" }
        });
        assert_eq!(decode_result(&rpc_error), Err(A2aError::Rpc));
        assert!(!is_retryable_rpc_error(&rpc_error));

        let invalid_params = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "error": { "code": -32602, "message": "bad params" }
        });
        assert!(is_retryable_rpc_error(&invalid_params));

        let wrapped = json!({ "jsonrpc": "2.0", "id": 1, "result": { "id": "t1" } });
        assert_eq!(decode_result(&wrapped).unwrap(), json!({ "id": "t1" }));

        let bare = json!({ "role": "agent", "parts": [] });
        assert_eq!(decode_result(&bare).unwrap(), bare);

        let string_result = json!({ "jsonrpc": "2.0", "id": 1, "result": "nope" });
        assert_eq!(
            decode_result(&string_result),
            Err(A2aError::InvalidResponse)
        );
    }
}
