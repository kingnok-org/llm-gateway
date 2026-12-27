//! Integration tests for the MCP Streamable HTTP client against wiremock.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use gateway_core::crypto::SecretString;
use gateway_core::error::McpError;
use gateway_core::model::McpTool;
use gateway_mcp::{MCP_PROTOCOL_VERSION, McpClient, McpServerContext};
use serde_json::{Value, json};
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

const TOKEN: &str = "mcp-test-token";
const SESSION_ID: &str = "sess-1";

struct ProtocolMock {
    tools_calls: Arc<AtomicUsize>,
    call_count: Arc<AtomicUsize>,
    sse_tools: bool,
}

impl ProtocolMock {
    fn new(sse_tools: bool) -> (Self, Arc<AtomicUsize>, Arc<AtomicUsize>) {
        let tools_calls = Arc::new(AtomicUsize::new(0));
        let call_count = Arc::new(AtomicUsize::new(0));
        (
            Self {
                tools_calls: tools_calls.clone(),
                call_count: call_count.clone(),
                sse_tools,
            },
            tools_calls,
            call_count,
        )
    }
}

fn rpc_error(id: Value, code: i64, message: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message }
    }))
}

fn search_tool() -> Value {
    json!({
        "name": "search",
        "title": "Web Search",
        "description": "Search documentation",
        "inputSchema": {
            "type": "object",
            "properties": { "q": { "type": "string" } },
            "required": ["q"]
        }
    })
}

fn echo_tool() -> Value {
    json!({
        "name": "echo",
        "description": "Echo input text",
        "inputSchema": {
            "type": "object",
            "properties": { "text": { "type": "string" } }
        },
        "annotations": { "readOnlyHint": true }
    })
}

impl Respond for ProtocolMock {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let body: Value = serde_json::from_slice(&request.body).unwrap_or(Value::Null);
        let method_name = body.get("method").and_then(Value::as_str).unwrap_or("");
        let id = body.get("id").cloned().unwrap_or(Value::Null);
        match method_name {
            "initialize" => {
                if request.headers.contains_key("mcp-session-id") {
                    return rpc_error(id, -32600, "session header must not be sent on initialize");
                }
                let requested = body
                    .pointer("/params/protocolVersion")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if requested != MCP_PROTOCOL_VERSION {
                    return rpc_error(id, -32602, "unexpected protocol version");
                }
                ResponseTemplate::new(200)
                    .insert_header("mcp-session-id", SESSION_ID)
                    .set_body_json(json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "protocolVersion": MCP_PROTOCOL_VERSION,
                            "capabilities": { "tools": { "listChanged": false } },
                            "serverInfo": { "name": "mock-mcp", "version": "1.0.0" }
                        }
                    }))
            }
            "notifications/initialized" => {
                if !body.get("id").is_none() || !has_header(request, "mcp-session-id", SESSION_ID) {
                    return ResponseTemplate::new(400);
                }
                ResponseTemplate::new(202)
            }
            "tools/list" => {
                if !has_header(request, "mcp-session-id", SESSION_ID)
                    || !has_header(request, "mcp-protocol-version", MCP_PROTOCOL_VERSION)
                {
                    return rpc_error(id, -32600, "missing MCP session headers");
                }
                if self.sse_tools {
                    self.tools_calls.fetch_add(1, Ordering::SeqCst);
                    let payload = json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": { "tools": [search_tool(), echo_tool()] }
                    });
                    let sse = format!("event: message\ndata: {payload}\n\n");
                    return ResponseTemplate::new(200).set_body_raw(sse, "text/event-stream");
                }
                let call = self.tools_calls.fetch_add(1, Ordering::SeqCst);
                let cursor = body.pointer("/params/cursor").and_then(Value::as_str);
                match (call, cursor) {
                    (0, None) => ResponseTemplate::new(200).set_body_json(json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": { "tools": [search_tool()], "nextCursor": "page-2" }
                    })),
                    (1, Some("page-2")) => ResponseTemplate::new(200).set_body_json(json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": { "tools": [search_tool(), echo_tool()] }
                    })),
                    _ => rpc_error(id, -32600, "unexpected pagination state"),
                }
            }
            "tools/call" => {
                if !has_header(request, "mcp-session-id", SESSION_ID) {
                    return rpc_error(id, -32600, "missing MCP session header");
                }
                let name = body
                    .pointer("/params/name")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let text = body
                    .pointer("/params/arguments/text")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if name != "echo" || text != "hello" {
                    return rpc_error(id, -32602, "unexpected tool call payload");
                }
                self.call_count.fetch_add(1, Ordering::SeqCst);
                ResponseTemplate::new(200).set_body_json(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "content": [{ "type": "text", "text": "echo: hello" }],
                        "isError": false
                    }
                }))
            }
            _ => rpc_error(id, -32601, "Method not found"),
        }
    }
}

fn has_header(request: &Request, name: &str, value: &str) -> bool {
    request
        .headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        == Some(value)
}

async fn discover(
    server: &MockServer,
    token: &SecretString,
    timeout: Duration,
) -> Result<Vec<McpTool>, McpError> {
    let url = format!("{}/mcp", server.uri());
    let ctx = McpServerContext {
        url: &url,
        auth_token: token,
        timeout,
    };
    McpClient::new().unwrap().discover_tools(&ctx).await
}

async fn call_tool(
    server: &MockServer,
    token: &SecretString,
    timeout: Duration,
    arguments: Value,
) -> Result<Value, McpError> {
    let url = format!("{}/mcp", server.uri());
    let ctx = McpServerContext {
        url: &url,
        auth_token: token,
        timeout,
    };
    McpClient::new()
        .unwrap()
        .call_tool(&ctx, "echo", arguments)
        .await
}

#[tokio::test]
async fn discovers_paginated_tools_with_bearer_auth_and_session_headers() {
    let server = MockServer::start().await;
    let token = SecretString::new(TOKEN);
    let (responder, tools_calls, call_count) = ProtocolMock::new(false);
    Mock::given(method("POST"))
        .and(path("/mcp"))
        .and(header("authorization", format!("Bearer {TOKEN}")))
        .respond_with(responder)
        .expect(4)
        .mount(&server)
        .await;

    let tools = discover(&server, &token, Duration::from_secs(5))
        .await
        .unwrap();
    assert_eq!(tools.len(), 2);
    assert_eq!(tools[0].name, "search");
    assert_eq!(tools[0].title.as_deref(), Some("Web Search"));
    assert_eq!(tools[0].description, "Search documentation");
    assert_eq!(
        tools[0].input_schema["properties"]["q"]["type"],
        json!("string")
    );
    assert_eq!(tools[1].name, "echo");
    assert_eq!(tools[1].title, None);
    assert_eq!(tools[1].annotations, Some(json!({ "readOnlyHint": true })));
    assert_eq!(tools_calls.load(Ordering::SeqCst), 2);
    assert_eq!(call_count.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn discovers_tools_from_sse_responses() {
    let server = MockServer::start().await;
    let token = SecretString::new(TOKEN);
    let (responder, tools_calls, _) = ProtocolMock::new(true);
    Mock::given(method("POST"))
        .and(path("/mcp"))
        .and(header("authorization", format!("Bearer {TOKEN}")))
        .respond_with(responder)
        .expect(3)
        .mount(&server)
        .await;

    let tools = discover(&server, &token, Duration::from_secs(5))
        .await
        .unwrap();
    assert_eq!(tools.len(), 2);
    assert_eq!(tools[0].name, "search");
    assert_eq!(tools[1].name, "echo");
    assert_eq!(tools_calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn initializes_and_calls_tool_with_arguments() {
    let server = MockServer::start().await;
    let token = SecretString::new(TOKEN);
    let (responder, _, call_count) = ProtocolMock::new(false);
    Mock::given(method("POST"))
        .and(path("/mcp"))
        .and(header("authorization", format!("Bearer {TOKEN}")))
        .respond_with(responder)
        .expect(3)
        .mount(&server)
        .await;

    let result = call_tool(
        &server,
        &token,
        Duration::from_secs(5),
        json!({ "text": "hello" }),
    )
    .await
    .unwrap();
    assert_eq!(result["content"][0]["text"], "echo: hello");
    assert_eq!(result["isError"], false);
    assert_eq!(call_count.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn omits_authorization_header_when_no_token_is_configured() {
    let server = MockServer::start().await;
    let token = SecretString::new("");
    Mock::given(method("POST"))
        .and(path("/mcp"))
        .respond_with(|request: &Request| {
            if request.headers.contains_key("authorization") {
                return ResponseTemplate::new(400);
            }
            let body: Value = serde_json::from_slice(&request.body).unwrap_or(Value::Null);
            let id = body.get("id").cloned().unwrap_or(Value::Null);
            match body.get("method").and_then(Value::as_str).unwrap_or("") {
                "initialize" => ResponseTemplate::new(200).set_body_json(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "protocolVersion": MCP_PROTOCOL_VERSION,
                        "capabilities": {},
                        "serverInfo": { "name": "no-auth", "version": "1" }
                    }
                })),
                "notifications/initialized" => ResponseTemplate::new(202),
                "tools/list" => ResponseTemplate::new(200).set_body_json(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": { "tools": [echo_tool()] }
                })),
                _ => rpc_error(id, -32601, "Method not found"),
            }
        })
        .expect(3)
        .mount(&server)
        .await;

    let tools = discover(&server, &token, Duration::from_secs(5))
        .await
        .unwrap();
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].name, "echo");
}

#[tokio::test]
async fn maps_upstream_http_failures_without_exposing_bodies() {
    let token = SecretString::new(TOKEN);

    for (status, expected) in [
        (401u16, McpError::Authentication),
        (403, McpError::Authentication),
        (429, McpError::RateLimited),
        (400, McpError::BadRequest),
        (503, McpError::Upstream(503)),
    ] {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/mcp"))
            .respond_with(
                ResponseTemplate::new(status).set_body_string("upstream-secret-body-must-not-leak"),
            )
            .mount(&server)
            .await;
        let error = discover(&server, &token, Duration::from_secs(5))
            .await
            .unwrap_err();
        assert_eq!(error, expected, "status {status}");
        assert!(!error.to_string().contains("upstream-secret"));
    }
}

#[tokio::test]
async fn maps_timeouts_returned_as_http_status() {
    let server = MockServer::start().await;
    let token = SecretString::new(TOKEN);
    Mock::given(method("POST"))
        .and(path("/mcp"))
        .respond_with(ResponseTemplate::new(504))
        .mount(&server)
        .await;
    let error = discover(&server, &token, Duration::from_secs(5))
        .await
        .unwrap_err();
    assert_eq!(error, McpError::Timeout);
}

#[tokio::test]
async fn maps_slow_upstream_to_timeout() {
    let server = MockServer::start().await;
    let token = SecretString::new(TOKEN);
    Mock::given(method("POST"))
        .and(path("/mcp"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_delay(Duration::from_millis(400))
                .set_body_json(json!({ "jsonrpc": "2.0", "id": 1, "result": {} })),
        )
        .mount(&server)
        .await;
    let error = discover(&server, &token, Duration::from_millis(50))
        .await
        .unwrap_err();
    assert_eq!(error, McpError::Timeout);
}

#[tokio::test]
async fn maps_json_rpc_errors_and_invalid_responses() {
    let server = MockServer::start().await;
    let token = SecretString::new(TOKEN);
    Mock::given(method("POST"))
        .and(path("/mcp"))
        .respond_with(|request: &Request| {
            let body: Value = serde_json::from_slice(&request.body).unwrap_or(Value::Null);
            let id = body.get("id").cloned().unwrap_or(Value::Null);
            match body.get("method").and_then(Value::as_str).unwrap_or("") {
                "initialize" => ResponseTemplate::new(200).set_body_json(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "protocolVersion": MCP_PROTOCOL_VERSION,
                        "capabilities": {},
                        "serverInfo": { "name": "mock", "version": "1" }
                    }
                })),
                "notifications/initialized" => ResponseTemplate::new(202),
                _ => ResponseTemplate::new(200).set_body_json(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": { "code": -32603, "message": "upstream-secret-detail" }
                })),
            }
        })
        .mount(&server)
        .await;
    let error = discover(&server, &token, Duration::from_secs(5))
        .await
        .unwrap_err();
    assert_eq!(error, McpError::Rpc);
    assert!(!error.to_string().contains("upstream-secret"));

    let invalid = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/mcp"))
        .respond_with(|request: &Request| {
            let body: Value = serde_json::from_slice(&request.body).unwrap_or(Value::Null);
            match body.get("method").and_then(Value::as_str).unwrap_or("") {
                "initialize" => ResponseTemplate::new(200).set_body_json(json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "result": { "protocolVersion": MCP_PROTOCOL_VERSION }
                })),
                "notifications/initialized" => ResponseTemplate::new(202),
                _ => ResponseTemplate::new(200).set_body_string("not-json"),
            }
        })
        .mount(&invalid)
        .await;
    let error = discover(&invalid, &token, Duration::from_secs(5))
        .await
        .unwrap_err();
    assert_eq!(error, McpError::InvalidResponse);
}

#[tokio::test]
async fn rejects_tool_lists_missing_the_tools_array() {
    let server = MockServer::start().await;
    let token = SecretString::new(TOKEN);
    Mock::given(method("POST"))
        .and(path("/mcp"))
        .respond_with(|request: &Request| {
            let body: Value = serde_json::from_slice(&request.body).unwrap_or(Value::Null);
            let id = body.get("id").cloned().unwrap_or(Value::Null);
            match body.get("method").and_then(Value::as_str).unwrap_or("") {
                "initialize" => ResponseTemplate::new(200).set_body_json(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": { "protocolVersion": MCP_PROTOCOL_VERSION }
                })),
                "notifications/initialized" => ResponseTemplate::new(202),
                _ => ResponseTemplate::new(200).set_body_json(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {}
                })),
            }
        })
        .mount(&server)
        .await;
    let error = discover(&server, &token, Duration::from_secs(5))
        .await
        .unwrap_err();
    assert_eq!(error, McpError::InvalidResponse);
}
