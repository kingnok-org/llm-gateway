//! Helpers shared by provider adapters.

use gateway_core::error::ProviderError;
use reqwest::StatusCode;
use serde_json::{Map, Value, json};
use uuid::Uuid;

/// Remove trailing slashes from a provider base URL.
pub(crate) fn normalize_base(base_url: &str) -> String {
    base_url.trim().trim_end_matches('/').to_owned()
}

/// Anthropic base URLs are roots (`https://api.anthropic.com`). Accept a
/// trailing `/v1` typed by the user without producing `/v1/v1/...`.
pub(crate) fn anthropic_root(base_url: &str) -> String {
    let normalized = normalize_base(base_url);
    normalized
        .strip_suffix("/v1")
        .map(str::to_owned)
        .unwrap_or(normalized)
}

/// Gemini base URLs are roots; accept a trailing `/v1beta` gracefully.
pub(crate) fn gemini_root(base_url: &str) -> String {
    let normalized = normalize_base(base_url);
    normalized
        .strip_suffix("/v1beta")
        .map(str::to_owned)
        .unwrap_or(normalized)
}

/// Map a non-success upstream HTTP status to a sanitized provider error.
pub(crate) fn map_status(status: StatusCode) -> ProviderError {
    match status.as_u16() {
        401 | 403 => ProviderError::Authentication,
        408 | 504 => ProviderError::Timeout,
        429 => ProviderError::RateLimited,
        400..=499 => ProviderError::BadRequest,
        code => ProviderError::Upstream(code),
    }
}

/// Map a reqwest error raised while sending/reading a request.
pub(crate) fn map_reqwest_error(error: &reqwest::Error) -> ProviderError {
    if error.is_timeout() {
        ProviderError::Timeout
    } else if error.is_connect() {
        ProviderError::Network
    } else if error.is_decode() {
        ProviderError::InvalidResponse
    } else {
        ProviderError::Network
    }
}

/// Map a reqwest error raised while streaming a response body.
pub(crate) fn map_stream_error(error: &reqwest::Error) -> ProviderError {
    if error.is_timeout() {
        ProviderError::Timeout
    } else {
        ProviderError::Stream
    }
}

/// Extract model names from a JSON model list response.
///
/// `container` is the top-level field holding the array (`data` for
/// OpenAI-compatible and Anthropic, `models` for Gemini). Returns the raw
/// entry count together with the deduplicated, non-empty model names, or
/// `None` when the container is missing or not an array.
pub(crate) fn parse_models(
    body: &Value,
    container: &str,
    id_keys: &[&str],
    strip_prefix: Option<&str>,
) -> Option<(usize, Vec<String>)> {
    let items = body.get(container)?.as_array()?;
    let mut models: Vec<String> = Vec::new();
    for item in items {
        let raw = id_keys
            .iter()
            .find_map(|key| item.get(*key).and_then(Value::as_str))
            .map(str::trim)
            .filter(|id| !id.is_empty());
        let Some(mut id) = raw else {
            continue;
        };
        if let Some(prefix) = strip_prefix
            && let Some(stripped) = id.strip_prefix(prefix)
        {
            id = stripped;
        }
        let id = id.trim();
        if id.is_empty() || models.iter().any(|existing| existing == id) {
            continue;
        }
        models.push(id.to_owned());
    }
    Some((items.len(), models))
}

/// Validate the upstream status and decode a JSON body. The raw error body is
/// intentionally never read or surfaced.
pub(crate) async fn read_json_response(
    response: reqwest::Response,
) -> Result<Value, ProviderError> {
    let status = response.status();
    if !status.is_success() {
        return Err(map_status(status));
    }
    response
        .json::<Value>()
        .await
        .map_err(|_| ProviderError::InvalidResponse)
}

/// Generate an OpenAI-style completion id.
pub(crate) fn completion_id() -> String {
    format!("chatcmpl-{}", Uuid::new_v4().simple())
}

/// Current Unix timestamp in seconds.
pub(crate) fn unix_timestamp() -> i64 {
    chrono::Utc::now().timestamp()
}

/// Extract plain text from an OpenAI message `content` value.
///
/// Only string content and arrays of `{ "type": "text", "text": "..." }`
/// parts are supported; images, audio and files are rejected explicitly.
pub(crate) fn extract_text_content(content: &Value) -> Result<String, ProviderError> {
    match content {
        Value::String(text) => Ok(text.clone()),
        Value::Array(parts) => {
            let mut text = String::new();
            for part in parts {
                let part_type = part.get("type").and_then(Value::as_str).unwrap_or("text");
                match part_type {
                    "text" => {
                        let value = part.get("text").and_then(Value::as_str).ok_or_else(|| {
                            ProviderError::Unsupported(
                                "text content part is missing `text`".to_owned(),
                            )
                        })?;
                        text.push_str(value);
                    }
                    other => {
                        return Err(ProviderError::Unsupported(format!(
                            "content part type `{other}` is not supported by this provider adapter yet"
                        )));
                    }
                }
            }
            Ok(text)
        }
        _ => Err(ProviderError::Unsupported(
            "message content must be a string or an array of text parts".to_owned(),
        )),
    }
}

/// Reject request fields that this adapter does not translate yet, instead of
/// silently dropping them.
pub(crate) fn reject_unsupported_fields(
    body: &Map<String, Value>,
    fields: &[(&str, &str)],
) -> Result<(), ProviderError> {
    for (field, hint) in fields {
        if body.get(*field).is_some_and(|value| !value.is_null()) {
            return Err(ProviderError::Unsupported(format!("`{field}` {hint}")));
        }
    }
    Ok(())
}

/// Convert OpenAI `stop` (string or array) into an optional list of strings.
pub(crate) fn stop_sequences(body: &Map<String, Value>) -> Option<Vec<String>> {
    match body.get("stop") {
        Some(Value::String(stop)) => Some(vec![stop.clone()]),
        Some(Value::Array(items)) => {
            let stops: Vec<String> = items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect();
            if stops.is_empty() { None } else { Some(stops) }
        }
        _ => None,
    }
}

/// Wrap one OpenAI streaming chunk as an SSE `data:` frame.
pub(crate) fn sse_frame(payload: &Value) -> String {
    format!("data: {payload}\n\n")
}

/// The standard OpenAI terminal SSE frame.
pub(crate) const SSE_DONE: &str = "data: [DONE]\n\n";

/// Build an OpenAI `chat.completion.chunk` object.
pub(crate) fn chunk_payload(
    id: &str,
    created: i64,
    model: &str,
    delta: Value,
    finish_reason: Option<&str>,
    usage: Option<Value>,
) -> Value {
    let mut payload = json!({
        "id": id,
        "object": "chat.completion.chunk",
        "created": created,
        "model": model,
        "choices": [{
            "index": 0,
            "delta": delta,
            "finish_reason": finish_reason,
        }],
    });
    if let Some(usage) = usage {
        payload["usage"] = usage;
    }
    payload
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roots_strip_optional_version_suffix() {
        assert_eq!(
            anthropic_root("https://api.anthropic.com/"),
            "https://api.anthropic.com"
        );
        assert_eq!(
            anthropic_root("https://api.anthropic.com/v1"),
            "https://api.anthropic.com"
        );
        assert_eq!(
            gemini_root("https://generativelanguage.googleapis.com/v1beta/"),
            "https://generativelanguage.googleapis.com"
        );
    }

    #[test]
    fn maps_upstream_statuses_without_leaking_bodies() {
        assert_eq!(
            map_status(StatusCode::UNAUTHORIZED),
            ProviderError::Authentication
        );
        assert_eq!(
            map_status(StatusCode::TOO_MANY_REQUESTS),
            ProviderError::RateLimited
        );
        assert_eq!(
            map_status(StatusCode::BAD_REQUEST),
            ProviderError::BadRequest
        );
        assert_eq!(
            map_status(StatusCode::GATEWAY_TIMEOUT),
            ProviderError::Timeout
        );
        assert_eq!(
            map_status(StatusCode::INTERNAL_SERVER_ERROR),
            ProviderError::Upstream(500)
        );
    }

    #[test]
    fn extracts_text_from_string_and_parts() {
        assert_eq!(extract_text_content(&json!("hello")).unwrap(), "hello");
        assert_eq!(
            extract_text_content(
                &json!([{"type": "text", "text": "he"}, {"type": "text", "text": "llo"}])
            )
            .unwrap(),
            "hello"
        );
        assert!(matches!(
            extract_text_content(&json!([{"type": "image_url"}])),
            Err(ProviderError::Unsupported(_))
        ));
    }

    #[test]
    fn converts_stop_values() {
        let body: Map<String, Value> = serde_json::from_value(json!({"stop": "END"})).unwrap();
        assert_eq!(stop_sequences(&body), Some(vec!["END".to_owned()]));
        let body: Map<String, Value> = serde_json::from_value(json!({"stop": ["A", "B"]})).unwrap();
        assert_eq!(
            stop_sequences(&body),
            Some(vec!["A".to_owned(), "B".to_owned()])
        );
    }
}
