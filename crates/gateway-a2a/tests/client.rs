//! Integration tests for the A2A invoke client against local wiremock
//! servers. No real external agents are contacted.

use std::time::Duration;

use gateway_a2a::{A2aClient, A2aInvokeContext};
use gateway_core::error::A2aError;
use serde_json::json;
use wiremock::matchers::{body_partial_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn context(server: &MockServer) -> A2aInvokeContext<'static> {
    A2aInvokeContext {
        url: Box::leak(server.uri().into_boxed_str()),
        timeout: Duration::from_secs(5),
    }
}

#[tokio::test]
async fn invokes_python_a2a_tasks_send_and_extracts_artifact_reply() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/tasks/send"))
        .and(body_partial_json(json!({
            "jsonrpc": "2.0",
            "method": "tasks/send",
            "params": {
                "message": {
                    "role": "user",
                    "content": { "type": "text", "text": "1 + 2 等于几" }
                }
            }
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "result": {
                "id": "task-1",
                "status": { "state": "completed" },
                "message": {
                    "role": "user",
                    "parts": [{ "type": "text", "text": "echoed prompt" }]
                },
                "artifacts": [{
                    "parts": [{ "type": "text", "text": "1 + 2 = 3" }]
                }]
            }
        })))
        .expect(1)
        .mount(&server)
        .await;

    let client = A2aClient::new().expect("client");
    let result = client
        .invoke(&context(&server), "1 + 2 等于几")
        .await
        .expect("invoke succeeds");
    assert_eq!(result.reply.as_deref(), Some("1 + 2 = 3"));
    assert_eq!(result.state.as_deref(), Some("completed"));
    assert_eq!(result.result["id"], "task-1");
}

#[tokio::test]
async fn falls_back_to_google_message_send_when_legacy_paths_are_missing() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/tasks/send"))
        .respond_with(ResponseTemplate::new(404))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/a2a/tasks/send"))
        .respond_with(ResponseTemplate::new(405))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/"))
        .and(body_partial_json(json!({
            "jsonrpc": "2.0",
            "method": "message/send",
            "params": {
                "message": {
                    "role": "user",
                    "kind": "message",
                    "parts": [{ "kind": "text", "text": "ping" }]
                }
            }
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "result": {
                "kind": "message",
                "role": "agent",
                "parts": [{ "kind": "text", "text": "pong" }]
            }
        })))
        .expect(1)
        .mount(&server)
        .await;

    let client = A2aClient::new().expect("client");
    let result = client
        .invoke(&context(&server), "ping")
        .await
        .expect("fallback succeeds");
    assert_eq!(result.reply.as_deref(), Some("pong"));
    assert_eq!(result.state, None);
}

#[tokio::test]
async fn invokes_task_only_endpoint_url_directly() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/custom/tasks/send"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "result": {
                "status": {
                    "state": "completed",
                    "message": {
                        "role": "agent",
                        "content": { "type": "text", "text": "direct" }
                    }
                }
            }
        })))
        .expect(1)
        .mount(&server)
        .await;

    let url = format!("{}/custom/tasks/send", server.uri());
    let ctx = A2aInvokeContext {
        url: &url,
        timeout: Duration::from_secs(5),
    };
    let client = A2aClient::new().expect("client");
    let result = client.invoke(&ctx, "hello").await.expect("direct succeeds");
    assert_eq!(result.reply.as_deref(), Some("direct"));
}

#[tokio::test]
async fn reports_sanitized_upstream_failures() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(401).set_body_string("secret upstream body"))
        .mount(&server)
        .await;
    let client = A2aClient::new().expect("client");
    let error = client
        .invoke(&context(&server), "hello")
        .await
        .expect_err("401 fails");
    assert_eq!(error, A2aError::Authentication);
    assert!(!error.to_string().contains("secret upstream body"));

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "error": { "code": -32603, "message": "internal secret detail" }
        })))
        .mount(&server)
        .await;
    let error = client
        .invoke(&context(&server), "hello")
        .await
        .expect_err("rpc error fails");
    assert_eq!(error, A2aError::Rpc);
    assert!(!error.to_string().contains("internal secret detail"));

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(302).insert_header("location", "http://127.0.0.1:1/"))
        .mount(&server)
        .await;
    let error = client
        .invoke(&context(&server), "hello")
        .await
        .expect_err("redirect is not followed");
    assert_eq!(error, A2aError::Upstream(302));

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_string("not json"))
        .mount(&server)
        .await;
    let error = client
        .invoke(&context(&server), "hello")
        .await
        .expect_err("invalid json fails");
    assert_eq!(error, A2aError::InvalidResponse);
}
