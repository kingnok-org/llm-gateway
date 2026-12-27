//! MCP Streamable HTTP client: initialize, tools/list and tools/call.

use std::collections::HashSet;
use std::time::Duration;

use gateway_core::crypto::SecretString;
use gateway_core::error::McpError;
use gateway_core::model::{McpTool, default_tool_input_schema};
use reqwest::StatusCode;
use reqwest::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE};
use serde_json::{Value, json};

/// Protocol version requested during MCP `initialize`.
pub const MCP_PROTOCOL_VERSION: &str = "2025-03-26";

/// Maximum accepted upstream response body size (4 MiB).
const MAX_RESPONSE_BYTES: usize = 4 * 1024 * 1024;
/// Maximum number of tools discovered from one server.
const MAX_TOOLS: usize = 500;
/// Maximum number of `tools/list` pages followed.
const MAX_PAGES: usize = 20;
/// Maximum serialized input schema size per tool (128 KiB).
const MAX_TOOL_SCHEMA_BYTES: usize = 128 * 1024;
/// Maximum description length stored per tool.
const MAX_TOOL_DESCRIPTION_CHARS: usize = 8000;
/// Maximum title length stored per tool.
const MAX_TOOL_TITLE_CHARS: usize = 300;
/// Maximum tool name length accepted.
const MAX_TOOL_NAME_CHARS: usize = 256;

/// Per-server connection settings for an upstream MCP server.
#[derive(Debug)]
pub struct McpServerContext<'a> {
    /// MCP Streamable HTTP endpoint URL (already validated).
    pub url: &'a str,
    /// Optional bearer token. Empty when the server needs no authentication.
    pub auth_token: &'a SecretString,
    /// Per-request timeout.
    pub timeout: Duration,
}

/// HTTP client for upstream MCP servers.
#[derive(Debug, Clone)]
pub struct McpClient {
    client: reqwest::Client,
}

impl McpClient {
    /// Build a client with redirects disabled (to keep SSRF validation sound).
    pub fn new() -> Result<Self, McpError> {
        let client = reqwest::Client::builder()
            .user_agent(concat!("ai-gateway/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(10))
            .pool_idle_timeout(Duration::from_secs(90))
            // Redirects could bypass SSRF validation of user-supplied MCP URLs.
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| McpError::Network)?;
        Ok(Self { client })
    }

    /// Connect to the MCP server, run `initialize`, and return the discovered
    /// tool list (following `nextCursor` pagination when present).
    pub async fn discover_tools(
        &self,
        ctx: &McpServerContext<'_>,
    ) -> Result<Vec<McpTool>, McpError> {
        let mut session = Session::new();
        self.initialize(ctx, &mut session).await?;

        let mut tools: Vec<McpTool> = Vec::new();
        let mut seen_names: HashSet<String> = HashSet::new();
        let mut seen_cursors: HashSet<String> = HashSet::new();
        let mut cursor: Option<String> = None;

        for page in 0..MAX_PAGES {
            let params = match cursor.as_deref() {
                Some(cursor) if !cursor.is_empty() => json!({ "cursor": cursor }),
                _ => json!({}),
            };
            let result = self
                .request(ctx, &mut session, "tools/list", Some(params))
                .await?;
            let entries = result
                .get("tools")
                .and_then(Value::as_array)
                .ok_or(McpError::InvalidResponse)?;
            for entry in entries {
                if let Some(tool) = parse_tool(entry)
                    && seen_names.insert(tool.name.clone())
                {
                    tools.push(tool);
                    if tools.len() > MAX_TOOLS {
                        return Err(McpError::InvalidResponse);
                    }
                }
            }

            match result
                .get("nextCursor")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
            {
                Some(next) => {
                    if !seen_cursors.insert(next.to_owned()) {
                        return Err(McpError::InvalidResponse);
                    }
                    cursor = Some(next.to_owned());
                }
                None => return Ok(tools),
            }

            if page + 1 == MAX_PAGES {
                return Err(McpError::InvalidResponse);
            }
        }
        Ok(tools)
    }

    /// Invoke a tool on the upstream MCP server and return its `tools/call`
    /// JSON-RPC result object.
    pub async fn call_tool(
        &self,
        ctx: &McpServerContext<'_>,
        tool_name: &str,
        arguments: Value,
    ) -> Result<Value, McpError> {
        let mut session = Session::new();
        self.initialize(ctx, &mut session).await?;
        let result = self
            .request(
                ctx,
                &mut session,
                "tools/call",
                Some(json!({ "name": tool_name, "arguments": arguments })),
            )
            .await?;
        if !result.is_object() {
            return Err(McpError::InvalidResponse);
        }
        Ok(result)
    }

    async fn initialize(
        &self,
        ctx: &McpServerContext<'_>,
        session: &mut Session,
    ) -> Result<(), McpError> {
        let params = json!({
            "protocolVersion": MCP_PROTOCOL_VERSION,
            "capabilities": {},
            "clientInfo": {
                "name": "ai-gateway",
                "version": env!("CARGO_PKG_VERSION")
            }
        });
        let result = self
            .request(ctx, session, "initialize", Some(params))
            .await?;
        let negotiated = result
            .get("protocolVersion")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty() && value.len() <= 64)
            .unwrap_or(MCP_PROTOCOL_VERSION);
        session.protocol_version = negotiated.to_owned();

        // The initialized notification has no id and expects an empty response.
        let notification = json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        });
        self.send_notification(ctx, session, &notification).await?;
        Ok(())
    }

    async fn request(
        &self,
        ctx: &McpServerContext<'_>,
        session: &mut Session,
        method: &str,
        params: Option<Value>,
    ) -> Result<Value, McpError> {
        let id = session.next_id;
        session.next_id += 1;
        let mut payload = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
        });
        if let Some(params) = params {
            payload["params"] = params;
        }
        let response = self.post(ctx, session, &payload).await?;
        decode_rpc_response(&response.body, response.is_event_stream, id)
    }

    async fn send_notification(
        &self,
        ctx: &McpServerContext<'_>,
        session: &mut Session,
        payload: &Value,
    ) -> Result<(), McpError> {
        let _ = self.post(ctx, session, payload).await?;
        Ok(())
    }

    async fn post(
        &self,
        ctx: &McpServerContext<'_>,
        session: &mut Session,
        payload: &Value,
    ) -> Result<RawResponse, McpError> {
        let mut builder = self
            .client
            .post(ctx.url.trim())
            .timeout(ctx.timeout)
            .header(CONTENT_TYPE, "application/json")
            .header(ACCEPT, "application/json, text/event-stream")
            .json(payload);
        if !ctx.auth_token.is_empty() {
            builder = builder.header(AUTHORIZATION, format!("Bearer {}", ctx.auth_token.expose()));
        }
        if let Some(session_id) = session.session_id.as_deref() {
            builder = builder.header("mcp-session-id", session_id);
        }
        if !session.protocol_version.is_empty() {
            builder = builder.header("mcp-protocol-version", session.protocol_version.as_str());
        }
        let response = builder
            .send()
            .await
            .map_err(|error| map_reqwest_error(&error))?;

        if let Some(value) = response
            .headers()
            .get("mcp-session-id")
            .and_then(|value| value.to_str().ok())
            .map(str::trim)
            .filter(|value| !value.is_empty() && value.len() <= 256)
        {
            session.session_id = Some(value.to_owned());
        }

        let status = response.status();
        if !status.is_success() {
            return Err(map_status(status));
        }
        if let Some(length) = response.content_length()
            && length > MAX_RESPONSE_BYTES as u64
        {
            return Err(McpError::InvalidResponse);
        }
        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        let is_event_stream = content_type.contains("text/event-stream");
        let bytes = response
            .bytes()
            .await
            .map_err(|error| map_reqwest_error(&error))?;
        if bytes.len() > MAX_RESPONSE_BYTES {
            return Err(McpError::InvalidResponse);
        }
        Ok(RawResponse {
            body: bytes.to_vec(),
            is_event_stream,
        })
    }
}

struct RawResponse {
    body: Vec<u8>,
    is_event_stream: bool,
}

struct Session {
    next_id: u64,
    session_id: Option<String>,
    protocol_version: String,
}

impl Session {
    fn new() -> Self {
        Self {
            next_id: 1,
            session_id: None,
            protocol_version: String::new(),
        }
    }
}

fn decode_rpc_response(
    body: &[u8],
    is_event_stream: bool,
    expected_id: u64,
) -> Result<Value, McpError> {
    if is_event_stream {
        let text = String::from_utf8_lossy(body);
        let messages = parse_sse_json_messages(&text);
        for message in messages {
            if let Some(result) = match_rpc_message(&message, expected_id)? {
                return Ok(result);
            }
        }
        return Err(McpError::InvalidResponse);
    }
    let value: Value = serde_json::from_slice(body).map_err(|_| McpError::InvalidResponse)?;
    match_rpc_message(&value, expected_id)?.ok_or(McpError::InvalidResponse)
}

/// Return `Some(result)` when the value is the response for `expected_id`.
/// Returns `Ok(None)` for unrelated messages and `Err` for JSON-RPC errors.
fn match_rpc_message(value: &Value, expected_id: u64) -> Result<Option<Value>, McpError> {
    if let Value::Array(items) = value {
        for item in items {
            if let Some(result) = match_rpc_message(item, expected_id)? {
                return Ok(Some(result));
            }
        }
        return Ok(None);
    }
    let object = value.as_object().ok_or(McpError::InvalidResponse)?;
    let matches_id = object
        .get("id")
        .map(|id| json_id_matches(id, expected_id))
        .unwrap_or(false);
    if !matches_id {
        return Ok(None);
    }
    if object.get("error").is_some_and(|error| !error.is_null()) {
        return Err(McpError::Rpc);
    }
    match object.get("result") {
        Some(result) => Ok(Some(result.clone())),
        None => Err(McpError::InvalidResponse),
    }
}

fn json_id_matches(id: &Value, expected_id: u64) -> bool {
    match id {
        Value::Number(number) => number.as_u64() == Some(expected_id),
        Value::String(text) => *text == expected_id.to_string(),
        _ => false,
    }
}

/// Parse SSE frames and decode every `data:` payload that is valid JSON.
fn parse_sse_json_messages(text: &str) -> Vec<Value> {
    let mut messages = Vec::new();
    let mut data_lines: Vec<&str> = Vec::new();
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line.is_empty() {
            push_sse_message(&mut data_lines, &mut messages);
            continue;
        }
        if line.starts_with(':') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("data:") {
            data_lines.push(rest.strip_prefix(' ').unwrap_or(rest));
        }
    }
    push_sse_message(&mut data_lines, &mut messages);
    messages
}

fn push_sse_message(data_lines: &mut Vec<&str>, messages: &mut Vec<Value>) {
    if data_lines.is_empty() {
        return;
    }
    let payload = data_lines.join("\n");
    data_lines.clear();
    if let Ok(value) = serde_json::from_str::<Value>(&payload) {
        messages.push(value);
    }
}

fn parse_tool(value: &Value) -> Option<McpTool> {
    let object = value.as_object()?;
    let raw_name = object.get("name")?.as_str()?.trim();
    if raw_name.is_empty()
        || raw_name.chars().count() > MAX_TOOL_NAME_CHARS
        || raw_name.chars().any(char::is_control)
    {
        return None;
    }
    let title = object
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| truncate_chars(value, MAX_TOOL_TITLE_CHARS));
    let description = object
        .get("description")
        .and_then(Value::as_str)
        .map(str::trim)
        .map(|value| truncate_chars(value, MAX_TOOL_DESCRIPTION_CHARS))
        .unwrap_or_default();
    let input_schema = object
        .get("inputSchema")
        .filter(|schema| schema.is_object())
        .cloned()
        .unwrap_or_else(default_tool_input_schema);
    if serde_json::to_string(&input_schema)
        .map(|text| text.len() > MAX_TOOL_SCHEMA_BYTES)
        .unwrap_or(true)
    {
        return None;
    }
    let annotations = object
        .get("annotations")
        .filter(|value| value.is_object())
        .cloned();
    Some(McpTool {
        name: raw_name.to_owned(),
        title,
        description,
        input_schema,
        annotations,
    })
}

fn truncate_chars(value: &str, max_chars: usize) -> String {
    if value.chars().count() <= max_chars {
        return value.to_owned();
    }
    value.chars().take(max_chars).collect()
}

fn map_status(status: StatusCode) -> McpError {
    match status.as_u16() {
        401 | 403 => McpError::Authentication,
        408 | 504 => McpError::Timeout,
        429 => McpError::RateLimited,
        400..=499 => McpError::BadRequest,
        code => McpError::Upstream(code),
    }
}

fn map_reqwest_error(error: &reqwest::Error) -> McpError {
    if error.is_timeout() {
        McpError::Timeout
    } else if error.is_connect() {
        McpError::Network
    } else if error.is_decode() {
        McpError::InvalidResponse
    } else {
        McpError::Network
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_tool_defaults_and_rejects_invalid_entries() {
        let tool = parse_tool(&json!({
            "name": "  search  ",
            "description": "  find docs  ",
            "title": " Search "
        }))
        .unwrap();
        assert_eq!(tool.name, "search");
        assert_eq!(tool.description, "find docs");
        assert_eq!(tool.title.as_deref(), Some("Search"));
        assert_eq!(tool.input_schema, json!({ "type": "object" }));
        assert_eq!(tool.annotations, None);

        assert!(parse_tool(&json!({ "name": "" })).is_none());
        assert!(parse_tool(&json!({ "name": "bad\nname" })).is_none());
        assert!(parse_tool(&json!({ "name": 42 })).is_none());
        assert!(parse_tool(&json!({ "description": "missing name" })).is_none());
        let non_object = parse_tool(&json!({ "name": "x", "inputSchema": "not-object" })).unwrap();
        assert_eq!(non_object.input_schema, json!({ "type": "object" }));
    }

    #[test]
    fn match_rpc_message_supports_string_ids_arrays_and_errors() {
        let single = json!({
            "jsonrpc": "2.0",
            "id": "7",
            "result": { "tools": [] }
        });
        assert_eq!(
            match_rpc_message(&single, 7).unwrap(),
            Some(json!({ "tools": [] }))
        );
        assert_eq!(match_rpc_message(&single, 8).unwrap(), None);

        let batch = json!([
            { "jsonrpc": "2.0", "id": 99, "result": {} },
            { "jsonrpc": "2.0", "id": 3, "result": { "ok": true } }
        ]);
        assert_eq!(
            match_rpc_message(&batch, 3).unwrap(),
            Some(json!({ "ok": true }))
        );

        let rpc_error = json!({
            "jsonrpc": "2.0",
            "id": 4,
            "error": { "code": -32603, "message": "secret" }
        });
        assert_eq!(match_rpc_message(&rpc_error, 4).unwrap_err(), McpError::Rpc);
        assert!(match_rpc_message(&json!({ "id": 5 }), 5).is_err());
    }

    #[test]
    fn sse_parser_ignores_comments_and_joins_multiline_data() {
        let payload = "{\n  \"jsonrpc\": \"2.0\",\n  \"id\": 1,\n  \"result\": {}\n}";
        let data_lines = payload
            .lines()
            .map(|line| format!("data: {line}"))
            .collect::<Vec<_>>()
            .join("\n");
        let body = format!(": keep-alive\nevent: message\n{data_lines}\n\n");
        let messages = parse_sse_json_messages(&body);
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0]["id"], 1);
        assert!(parse_sse_json_messages("data: not-json\n\n").is_empty());
    }
}
