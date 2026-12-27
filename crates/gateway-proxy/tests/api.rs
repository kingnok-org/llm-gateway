//! End-to-end HTTP tests for the proxy crate using an in-memory SQLite store
//! and local wiremock upstreams. No real LLM API is contacted.

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode, header};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use gateway_core::config::Settings;
use gateway_core::crypto::SecretString;
use gateway_proxy::build_router;
use gateway_proxy::state::AppState;
use gateway_storage::DatabaseStore;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use wiremock::matchers::{body_partial_json, header as header_matcher, method, path};
use wiremock::{Mock, MockServer, Respond, ResponseTemplate};

const ADMIN_TOKEN: &str = "admin-test-token";
const UPSTREAM_KEY: &str = "upstream-secret-12345678";
const LEAK_MARKER: &str = "upstream-secret-body-must-not-leak";

struct TestApp {
    router: Router,
    state: Arc<AppState>,
}

struct TestResponse {
    status: StatusCode,
    headers: HeaderMap,
    body: Vec<u8>,
}

impl TestResponse {
    fn text(&self) -> String {
        String::from_utf8(self.body.clone()).expect("utf8 body")
    }

    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).expect("json body")
    }
}

async fn app() -> TestApp {
    app_with_allow_private_upstreams(true).await
}

async fn app_with_allow_private_upstreams(allow_private_upstreams: bool) -> TestApp {
    let settings = Settings {
        host: "127.0.0.1".to_owned(),
        port: 0,
        database_url: "sqlite::memory:".to_owned(),
        master_key: SecretString::new(STANDARD.encode([7u8; 32])),
        admin_token: Some(SecretString::new(ADMIN_TOKEN)),
        allow_private_upstreams,
        cors_origins: Vec::new(),
        max_body_bytes: 2 * 1024 * 1024,
        a2a_max_age_secs: 45,
        a2a_prune_interval_secs: 15,
    };
    let store = DatabaseStore::connect(&settings.database_url)
        .await
        .expect("connect store");
    store.migrate().await.expect("migrate");
    let state = AppState::new(settings, store).await.expect("state");
    let router = build_router(state.clone());
    TestApp { router, state }
}

async fn send(router: &Router, request: Request<Body>) -> TestResponse {
    let response = router
        .clone()
        .oneshot(request)
        .await
        .expect("router is infallible");
    let status = response.status();
    let headers = response.headers().clone();
    let body = response
        .into_body()
        .collect()
        .await
        .expect("collect body")
        .to_bytes()
        .to_vec();
    TestResponse {
        status,
        headers,
        body,
    }
}

fn admin_request(
    method: &str,
    uri: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> Request<Body> {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(token) = token {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    if body.is_some() {
        builder = builder.header(header::CONTENT_TYPE, "application/json");
    }
    builder
        .body(body.map_or_else(Body::empty, |value| Body::from(value.to_string())))
        .expect("request")
}

fn gateway_request(
    method: &str,
    uri: &str,
    key: Option<&str>,
    body: Option<Value>,
) -> Request<Body> {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(key) = key {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {key}"));
    }
    if body.is_some() {
        builder = builder.header(header::CONTENT_TYPE, "application/json");
    }
    builder
        .body(body.map_or_else(Body::empty, |value| Body::from(value.to_string())))
        .expect("request")
}

async fn create_provider(router: &Router, body: Value) -> Value {
    let response = send(
        router,
        admin_request("POST", "/api/v1/providers", Some(ADMIN_TOKEN), Some(body)),
    )
    .await;
    assert_eq!(
        response.status,
        StatusCode::CREATED,
        "create failed: {}",
        response.text()
    );
    response.json()
}

async fn create_org_key(router: &Router, name: &str, code: &str, provider_ids: &[&str]) -> String {
    let response = send(
        router,
        admin_request(
            "POST",
            "/api/v1/organizations",
            Some(ADMIN_TOKEN),
            Some(json!({
                "name": name,
                "code": code,
                "provider_ids": provider_ids
            })),
        ),
    )
    .await;
    assert_eq!(
        response.status,
        StatusCode::CREATED,
        "create organization failed: {}",
        response.text()
    );
    response.json()["api_key"]
        .as_str()
        .expect("generated gateway key")
        .to_owned()
}

fn provider_payload(name: &str, base_url: &str, models: &[&str]) -> Value {
    json!({
        "name": name,
        "kind": "openai_compatible",
        "base_url": base_url,
        "api_key": UPSTREAM_KEY,
        "models": models,
        "enabled": true,
        "timeout_secs": 30
    })
}

fn sorted_strings(value: &Value) -> Vec<String> {
    let mut items: Vec<String> = value
        .as_array()
        .expect("array value")
        .iter()
        .map(|item| item.as_str().expect("string item").to_owned())
        .collect();
    items.sort();
    items
}

#[tokio::test]
async fn admin_api_requires_token_and_health_sets_request_id() {
    let app = app().await;

    let health = send(
        &app.router,
        Request::builder()
            .uri("/healthz")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(health.status, StatusCode::OK);
    assert_eq!(health.json()["status"], "ok");
    assert!(health.headers.contains_key("x-request-id"));

    let missing = send(
        &app.router,
        admin_request("GET", "/api/v1/providers", None, None),
    )
    .await;
    assert_eq!(missing.status, StatusCode::UNAUTHORIZED);
    assert_eq!(missing.json()["error"]["type"], "authentication_error");
    assert_eq!(missing.json()["error"]["code"], "invalid_api_key");

    let wrong = send(
        &app.router,
        admin_request("GET", "/api/v1/providers", Some("wrong-token"), None),
    )
    .await;
    assert_eq!(wrong.status, StatusCode::UNAUTHORIZED);

    let ok = send(
        &app.router,
        admin_request("GET", "/api/v1/providers", Some(ADMIN_TOKEN), None),
    )
    .await;
    assert_eq!(ok.status, StatusCode::OK);
    assert_eq!(ok.json()["total"], 0);
    assert_eq!(ok.json()["items"], json!([]));
}

#[tokio::test]
async fn provider_crud_masks_keys_and_preserves_them_on_update() {
    let app = app().await;
    let upstream = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .and(header_matcher(
            "authorization",
            format!("Bearer {UPSTREAM_KEY}"),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "object": "list",
            "data": [{"id": "demo-chat"}, {"id": "demo-mini"}]
        })))
        .expect(2)
        .mount(&upstream)
        .await;

    let base_url = format!("{}/v1/", upstream.uri());
    let created = create_provider(
        &app.router,
        json!({
            "name": "  Demo OpenAI  ",
            "kind": "openai_compatible",
            "base_url": base_url,
            "api_key": UPSTREAM_KEY,
            "models": ["demo-chat", " demo-chat ", "demo-mini"],
            "timeout_secs": 30
        }),
    )
    .await;
    let id = created["id"].as_str().expect("id").to_owned();
    assert_eq!(created["name"], "Demo OpenAI");
    assert_eq!(created["base_url"], format!("{}/v1", upstream.uri()));
    assert_eq!(created["models"], json!(["demo-chat", "demo-mini"]));
    assert_eq!(created["enabled"], true);
    assert_eq!(created["api_key_masked"], "••••••••5678");
    assert!(!created.to_string().contains(UPSTREAM_KEY));

    let listed = send(
        &app.router,
        admin_request("GET", "/api/v1/providers", Some(ADMIN_TOKEN), None),
    )
    .await;
    assert_eq!(listed.status, StatusCode::OK);
    assert_eq!(listed.json()["total"], 1);
    assert!(!listed.text().contains(UPSTREAM_KEY));

    let tested = send(
        &app.router,
        admin_request(
            "POST",
            &format!("/api/v1/providers/{id}/test"),
            Some(ADMIN_TOKEN),
            None,
        ),
    )
    .await;
    assert_eq!(tested.status, StatusCode::OK);
    assert_eq!(tested.json()["ok"], true);
    assert_eq!(tested.json()["model_count"], 2);
    assert_eq!(tested.json()["models"], json!(["demo-chat", "demo-mini"]));
    assert!(tested.json()["latency_ms"].is_u64());

    // Update without api_key: the stored key must be kept and still usable.
    let updated = send(
        &app.router,
        admin_request(
            "PUT",
            &format!("/api/v1/providers/{id}"),
            Some(ADMIN_TOKEN),
            Some(json!({
                "name": "Demo Renamed",
                "kind": "openai_compatible",
                "base_url": format!("{}/v1", upstream.uri()),
                "models": ["demo-chat"],
                "enabled": false,
                "timeout_secs": 45
            })),
        ),
    )
    .await;
    assert_eq!(updated.status, StatusCode::OK, "{}", updated.text());
    let updated_json = updated.json();
    assert_eq!(updated_json["name"], "Demo Renamed");
    assert_eq!(updated_json["enabled"], false);
    assert_eq!(updated_json["timeout_secs"], 45);
    assert_eq!(updated_json["models"], json!(["demo-chat"]));
    assert_eq!(updated_json["api_key_masked"], "••••••••5678");
    assert!(!updated.text().contains(UPSTREAM_KEY));

    let cached = app.state.find_provider(&id).await.expect("cached provider");
    assert_eq!(cached.api_key.expose(), UPSTREAM_KEY);
    assert!(!cached.enabled);

    // Second connectivity test uses the preserved key (mock expects 2 calls).
    let tested_again = send(
        &app.router,
        admin_request(
            "POST",
            &format!("/api/v1/providers/{id}/test"),
            Some(ADMIN_TOKEN),
            None,
        ),
    )
    .await;
    assert_eq!(tested_again.json()["ok"], true);

    // Rotate the key: masked hint changes and nothing leaks.
    let rotated = send(
        &app.router,
        admin_request(
            "PUT",
            &format!("/api/v1/providers/{id}"),
            Some(ADMIN_TOKEN),
            Some(json!({
                "name": "Demo Renamed",
                "kind": "openai_compatible",
                "base_url": format!("{}/v1", upstream.uri()),
                "api_key": "rotated-secret-87654321",
                "models": ["demo-chat"],
                "enabled": true,
                "timeout_secs": 45
            })),
        ),
    )
    .await;
    assert_eq!(rotated.status, StatusCode::OK);
    assert_eq!(rotated.json()["api_key_masked"], "••••••••4321");
    assert!(!rotated.text().contains("rotated-secret-87654321"));
    assert_eq!(
        app.state.find_provider(&id).await.unwrap().api_key.expose(),
        "rotated-secret-87654321"
    );

    // A second provider may not reuse the name (case-insensitive).
    let duplicate = send(
        &app.router,
        admin_request(
            "POST",
            "/api/v1/providers",
            Some(ADMIN_TOKEN),
            Some(provider_payload(
                "demo renamed",
                "https://api.example.com/v1",
                &["other"],
            )),
        ),
    )
    .await;
    assert_eq!(duplicate.status, StatusCode::CONFLICT);
    assert_eq!(duplicate.json()["error"]["code"], "conflict");

    // Validation failures never touch the database.
    for payload in [
        json!({"name": "Bad", "kind": "openai_compatible", "base_url": "ftp://example.com", "models": ["m"]}),
        json!({"name": "Bad", "kind": "openai_compatible", "base_url": "https://api.example.com/v1", "models": []}),
        json!({"name": "  ", "kind": "openai_compatible", "base_url": "https://api.example.com/v1", "models": ["m"]}),
        json!({"name": "Bad", "kind": "openai_compatible", "base_url": "https://api.example.com/v1", "models": ["m"], "timeout_secs": 0}),
    ] {
        let response = send(
            &app.router,
            admin_request(
                "POST",
                "/api/v1/providers",
                Some(ADMIN_TOKEN),
                Some(payload),
            ),
        )
        .await;
        assert_eq!(
            response.status,
            StatusCode::BAD_REQUEST,
            "{}",
            response.text()
        );
        assert_eq!(response.json()["error"]["type"], "invalid_request_error");
    }

    let deleted = send(
        &app.router,
        admin_request(
            "DELETE",
            &format!("/api/v1/providers/{id}"),
            Some(ADMIN_TOKEN),
            None,
        ),
    )
    .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    let missing = send(
        &app.router,
        admin_request(
            "GET",
            &format!("/api/v1/providers/{id}"),
            Some(ADMIN_TOKEN),
            None,
        ),
    )
    .await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    let after = send(
        &app.router,
        admin_request("GET", "/api/v1/providers", Some(ADMIN_TOKEN), None),
    )
    .await;
    assert_eq!(after.json()["total"], 0);
}

#[tokio::test]
async fn provider_test_endpoint_sanitizes_upstream_failures() {
    let app = app().await;
    let upstream = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(401).set_body_raw(
            format!("{{\"error\":{{\"message\":\"{LEAK_MARKER}\"}}}}"),
            "application/json",
        ))
        .expect(1)
        .mount(&upstream)
        .await;

    let created = create_provider(
        &app.router,
        provider_payload(
            "Broken Auth",
            &format!("{}/v1", upstream.uri()),
            &["demo-chat"],
        ),
    )
    .await;
    let id = created["id"].as_str().unwrap();
    let tested = send(
        &app.router,
        admin_request(
            "POST",
            &format!("/api/v1/providers/{id}/test"),
            Some(ADMIN_TOKEN),
            None,
        ),
    )
    .await;
    assert_eq!(tested.status, StatusCode::OK);
    assert_eq!(tested.json()["ok"], false);
    assert_eq!(tested.json()["model_count"], Value::Null);
    assert_eq!(tested.json()["models"], json!([]));
    assert!(
        tested.json()["message"]
            .as_str()
            .unwrap()
            .contains("鉴权失败")
    );
    assert!(!tested.text().contains(LEAK_MARKER));
}

#[tokio::test]
async fn provider_draft_test_lists_models_and_reuses_stored_key() {
    let app = app().await;
    let upstream = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .and(header_matcher(
            "authorization",
            format!("Bearer {UPSTREAM_KEY}"),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "object": "list",
            "data": [
                {"id": "draft-chat"},
                {"id": "draft-mini"},
                {"id": "draft-chat"}
            ]
        })))
        .expect(2)
        .mount(&upstream)
        .await;

    let base_url = format!("{}/v1", upstream.uri());

    // Admin auth is still required for the draft test endpoint.
    let unauthorized = send(
        &app.router,
        admin_request(
            "POST",
            "/api/v1/providers/test",
            None,
            Some(json!({
                "kind": "openai_compatible",
                "base_url": base_url,
                "api_key": UPSTREAM_KEY,
                "timeout_secs": 10
            })),
        ),
    )
    .await;
    assert_eq!(unauthorized.status, StatusCode::UNAUTHORIZED);

    // Unsaved config with an explicit API key returns the upstream model names.
    let probed = send(
        &app.router,
        admin_request(
            "POST",
            "/api/v1/providers/test",
            Some(ADMIN_TOKEN),
            Some(json!({
                "kind": "openai_compatible",
                "base_url": base_url,
                "api_key": UPSTREAM_KEY,
                "timeout_secs": 10
            })),
        ),
    )
    .await;
    assert_eq!(probed.status, StatusCode::OK, "{}", probed.text());
    assert_eq!(probed.json()["ok"], true);
    assert_eq!(probed.json()["model_count"], 3);
    assert_eq!(probed.json()["models"], json!(["draft-chat", "draft-mini"]));
    assert!(!probed.text().contains(UPSTREAM_KEY));

    // Editing an existing provider may leave the key blank; the stored key is reused.
    let created = create_provider(
        &app.router,
        provider_payload("Stored Key Demo", &base_url, &["draft-chat"]),
    )
    .await;
    let provider_id = created["id"].as_str().unwrap();
    let reused = send(
        &app.router,
        admin_request(
            "POST",
            "/api/v1/providers/test",
            Some(ADMIN_TOKEN),
            Some(json!({
                "kind": "openai_compatible",
                "base_url": base_url,
                "api_key": "",
                "provider_id": provider_id,
                "timeout_secs": 10
            })),
        ),
    )
    .await;
    assert_eq!(reused.status, StatusCode::OK, "{}", reused.text());
    assert_eq!(reused.json()["ok"], true);
    assert_eq!(reused.json()["models"], json!(["draft-chat", "draft-mini"]));

    // Draft test rejects invalid timeout and never leaks upstream errors.
    let bad_timeout = send(
        &app.router,
        admin_request(
            "POST",
            "/api/v1/providers/test",
            Some(ADMIN_TOKEN),
            Some(json!({
                "kind": "openai_compatible",
                "base_url": base_url,
                "timeout_secs": 0
            })),
        ),
    )
    .await;
    assert_eq!(bad_timeout.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn gateway_requires_key_and_routes_openai_chat_completions() {
    let app = app().await;
    let upstream = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .and(header_matcher(
            "authorization",
            format!("Bearer {UPSTREAM_KEY}"),
        ))
        .and(body_partial_json(json!({
            "model": "demo-chat",
            "stream": false,
            "extra": "kept",
            "messages": [{"role": "user", "content": "Hi"}]
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "chatcmpl-proxy-fixture",
            "object": "chat.completion",
            "created": 1766000000,
            "model": "demo-chat",
            "choices": [{
                "index": 0,
                "message": {"role": "assistant", "content": "Hello via gateway"},
                "finish_reason": "stop"
            }],
            "usage": {"prompt_tokens": 3, "completion_tokens": 4, "total_tokens": 7}
        })))
        .expect(1)
        .mount(&upstream)
        .await;

    let provider = create_provider(
        &app.router,
        provider_payload(
            "Routing Demo",
            &format!("{}/v1", upstream.uri()),
            &["demo-chat"],
        ),
    )
    .await;
    let provider_id = provider["id"].as_str().expect("provider id");
    let gateway_key =
        create_org_key(&app.router, "Routing Org", "routing-org", &[provider_id]).await;

    let unauthorized = send(
        &app.router,
        gateway_request("GET", "/v1/models", None, None),
    )
    .await;
    assert_eq!(unauthorized.status, StatusCode::UNAUTHORIZED);
    assert_eq!(unauthorized.json()["error"]["code"], "invalid_api_key");

    let models = send(
        &app.router,
        gateway_request("GET", "/v1/models", Some(&gateway_key), None),
    )
    .await;
    assert_eq!(models.status, StatusCode::OK);
    assert_eq!(models.json()["object"], "list");
    assert_eq!(models.json()["data"][0]["id"], "demo-chat");
    assert_eq!(models.json()["data"][0]["object"], "model");
    assert_eq!(models.json()["data"][0]["owned_by"], "Routing Demo");

    let completion = send(
        &app.router,
        gateway_request(
            "POST",
            "/v1/chat/completions",
            Some(&gateway_key),
            Some(json!({
                "model": "demo-chat",
                "messages": [{"role": "user", "content": "Hi"}],
                "extra": "kept"
            })),
        ),
    )
    .await;
    assert_eq!(completion.status, StatusCode::OK, "{}", completion.text());
    assert_eq!(completion.json()["id"], "chatcmpl-proxy-fixture");
    assert_eq!(
        completion.json()["choices"][0]["message"]["content"],
        "Hello via gateway"
    );

    let missing_model = send(
        &app.router,
        gateway_request(
            "POST",
            "/v1/chat/completions",
            Some(&gateway_key),
            Some(
                json!({"model": "missing-model", "messages": [{"role": "user", "content": "Hi"}]}),
            ),
        ),
    )
    .await;
    assert_eq!(missing_model.status, StatusCode::NOT_FOUND);
    assert_eq!(missing_model.json()["error"]["code"], "model_not_found");
    assert_eq!(missing_model.json()["error"]["param"], "model");

    let invalid_stream = send(
        &app.router,
        gateway_request(
            "POST",
            "/v1/chat/completions",
            Some(&gateway_key),
            Some(json!({"model": "demo-chat", "messages": [{"role": "user", "content": "Hi"}], "stream": "yes"})),
        ),
    )
    .await;
    assert_eq!(invalid_stream.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        invalid_stream.json()["error"]["type"],
        "invalid_request_error"
    );

    let invalid_json = send(
        &app.router,
        Request::builder()
            .method("POST")
            .uri("/v1/chat/completions")
            .header(header::AUTHORIZATION, format!("Bearer {gateway_key}"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from("{not json"))
            .unwrap(),
    )
    .await;
    assert_eq!(invalid_json.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        invalid_json.json()["error"]["type"],
        "invalid_request_error"
    );
}

#[tokio::test]
async fn gateway_streams_sse_and_sanitizes_upstream_errors() {
    let app = app().await;
    let upstream = MockServer::start().await;
    let sse_fixture = concat!(
        "data: {\"id\":\"chatcmpl-stream\",\"object\":\"chat.completion.chunk\",\"created\":1766000000,\"model\":\"stream-model\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"\"},\"finish_reason\":null}]}\n\n",
        "data: {\"id\":\"chatcmpl-stream\",\"object\":\"chat.completion.chunk\",\"created\":1766000000,\"model\":\"stream-model\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Hello\"},\"finish_reason\":null}]}\n\n",
        "data: {\"id\":\"chatcmpl-stream\",\"object\":\"chat.completion.chunk\",\"created\":1766000000,\"model\":\"stream-model\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\" stream\"},\"finish_reason\":null}]}\n\n",
        "data: {\"id\":\"chatcmpl-stream\",\"object\":\"chat.completion.chunk\",\"created\":1766000000,\"model\":\"stream-model\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
        "data: [DONE]\n\n"
    );
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .and(body_partial_json(
            json!({"model": "stream-model", "stream": true}),
        ))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("content-type", "text/event-stream")
                .set_body_raw(sse_fixture, "text/event-stream"),
        )
        .expect(1)
        .mount(&upstream)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .and(body_partial_json(json!({"model": "fail-model"})))
        .respond_with(ResponseTemplate::new(500).set_body_raw(
            format!("{{\"error\":{{\"message\":\"{LEAK_MARKER}\"}}}}"),
            "application/json",
        ))
        .expect(1)
        .mount(&upstream)
        .await;

    let provider = create_provider(
        &app.router,
        provider_payload(
            "Streaming Demo",
            &format!("{}/v1", upstream.uri()),
            &["stream-model", "fail-model"],
        ),
    )
    .await;
    let provider_id = provider["id"].as_str().expect("provider id");
    let gateway_key = create_org_key(
        &app.router,
        "Streaming Org",
        "streaming-org",
        &[provider_id],
    )
    .await;

    let streamed = send(
        &app.router,
        gateway_request(
            "POST",
            "/v1/chat/completions",
            Some(&gateway_key),
            Some(json!({"model": "stream-model", "stream": true, "messages": [{"role": "user", "content": "Hi"}]})),
        ),
    )
    .await;
    assert_eq!(streamed.status, StatusCode::OK);
    assert_eq!(
        streamed
            .headers
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some("text/event-stream; charset=utf-8")
    );
    assert_eq!(streamed.text(), sse_fixture);

    let failed = send(
        &app.router,
        gateway_request(
            "POST",
            "/v1/chat/completions",
            Some(&gateway_key),
            Some(json!({"model": "fail-model", "messages": [{"role": "user", "content": "Hi"}]})),
        ),
    )
    .await;
    assert_eq!(failed.status, StatusCode::BAD_GATEWAY);
    assert_eq!(failed.json()["error"]["code"], "upstream_error");
    assert_eq!(
        failed.json()["error"]["message"],
        "Upstream provider returned an error."
    );
    assert!(!failed.text().contains(LEAK_MARKER));
}

#[tokio::test]
async fn directory_crud_manages_organizations_users_and_applications() {
    let app = app().await;
    let upstream_a = MockServer::start().await;
    let upstream_b = MockServer::start().await;
    let provider_a = create_provider(
        &app.router,
        provider_payload(
            "Provider A",
            &format!("{}/v1", upstream_a.uri()),
            &["model-a"],
        ),
    )
    .await;
    let provider_a_id = provider_a["id"].as_str().expect("provider a id").to_owned();
    let provider_b = create_provider(
        &app.router,
        provider_payload(
            "Provider B",
            &format!("{}/v1", upstream_b.uri()),
            &["model-b"],
        ),
    )
    .await;
    let provider_b_id = provider_b["id"].as_str().expect("provider b id").to_owned();

    let unauthorized = send(
        &app.router,
        admin_request("GET", "/api/v1/organizations", None, None),
    )
    .await;
    assert_eq!(unauthorized.status, StatusCode::UNAUTHORIZED);

    // Organization create + uniqueness / validation checks.
    let org_created = send(
        &app.router,
        admin_request(
            "POST",
            "/api/v1/organizations",
            Some(ADMIN_TOKEN),
            Some(json!({
                "name": "  平台研发部  ",
                "code": "rd-01",
                "description": " 负责网关平台 ",
                "enabled": true,
                "provider_ids": [provider_a_id.clone(), provider_b_id.clone()]
            })),
        ),
    )
    .await;
    assert_eq!(
        org_created.status,
        StatusCode::CREATED,
        "create org failed: {}",
        org_created.text()
    );
    let org = org_created.json();
    let org_id = org["id"].as_str().expect("org id").to_owned();
    let org_api_key = org["api_key"]
        .as_str()
        .expect("org one-time key")
        .to_owned();
    assert!(org_api_key.starts_with("gw_"));
    assert_eq!(
        org["api_key_masked"],
        format!("••••••••{}", &org_api_key[org_api_key.len() - 4..])
    );
    assert_eq!(org["name"], "平台研发部");
    assert_eq!(org["code"], "rd-01");
    assert_eq!(org["description"], "负责网关平台");
    assert_eq!(org["enabled"], true);
    assert_eq!(
        sorted_strings(&org["provider_ids"]),
        sorted_strings(&json!([provider_a_id.clone(), provider_b_id.clone()]))
    );

    // Provider associations are mandatory on create and update.
    let missing_provider = send(
        &app.router,
        admin_request(
            "POST",
            "/api/v1/organizations",
            Some(ADMIN_TOKEN),
            Some(json!({"name": "无供应商部门", "code": "no-provider"})),
        ),
    )
    .await;
    assert_eq!(missing_provider.status, StatusCode::BAD_REQUEST);
    assert!(missing_provider.text().contains("至少关联 1 个供应商"));

    let unknown_provider = send(
        &app.router,
        admin_request(
            "POST",
            "/api/v1/organizations",
            Some(ADMIN_TOKEN),
            Some(json!({
                "name": "未知供应商部门",
                "code": "unknown-provider",
                "provider_ids": ["missing-provider"]
            })),
        ),
    )
    .await;
    assert_eq!(unknown_provider.status, StatusCode::BAD_REQUEST);
    assert!(unknown_provider.text().contains("关联的供应商不存在"));

    let duplicate_org_name = send(
        &app.router,
        admin_request(
            "POST",
            "/api/v1/organizations",
            Some(ADMIN_TOKEN),
            Some(json!({
                "name": "平台研发部",
                "code": "rd-02",
                "provider_ids": [provider_a_id.clone()]
            })),
        ),
    )
    .await;
    assert_eq!(duplicate_org_name.status, StatusCode::CONFLICT);
    assert_eq!(duplicate_org_name.json()["error"]["code"], "conflict");

    let duplicate_org_code = send(
        &app.router,
        admin_request(
            "POST",
            "/api/v1/organizations",
            Some(ADMIN_TOKEN),
            Some(json!({
                "name": "其他部门",
                "code": "RD-01",
                "provider_ids": [provider_a_id.clone()]
            })),
        ),
    )
    .await;
    assert_eq!(duplicate_org_code.status, StatusCode::CONFLICT);

    let bad_org_code = send(
        &app.router,
        admin_request(
            "POST",
            "/api/v1/organizations",
            Some(ADMIN_TOKEN),
            Some(json!({"name": "坏编码部门", "code": "bad code"})),
        ),
    )
    .await;
    assert_eq!(bad_org_code.status, StatusCode::BAD_REQUEST);

    // User create + org link + validation.
    let user_created = send(
        &app.router,
        admin_request(
            "POST",
            "/api/v1/users",
            Some(ADMIN_TOKEN),
            Some(json!({
                "name": "张三",
                "email": "ZhangSan@Example.com",
                "phone": "13800000000",
                "role": "管理员",
                "organization_id": org_id.clone(),
                "enabled": true,
                "provider_ids": [provider_a_id.clone()]
            })),
        ),
    )
    .await;
    assert_eq!(
        user_created.status,
        StatusCode::CREATED,
        "create user failed: {}",
        user_created.text()
    );
    let user = user_created.json();
    let user_id = user["id"].as_str().expect("user id").to_owned();
    let user_api_key = user["api_key"]
        .as_str()
        .expect("user one-time key")
        .to_owned();
    assert!(user_api_key.starts_with("gw_"));
    assert_ne!(user_api_key, org_api_key);
    assert_eq!(user["email"], "ZhangSan@Example.com");
    assert_eq!(user["role"], "管理员");
    assert_eq!(user["organization_id"], org_id.as_str());
    assert_eq!(user["organization_name"], "平台研发部");
    assert_eq!(user["provider_ids"], json!([provider_a_id.clone()]));

    let duplicate_email = send(
        &app.router,
        admin_request(
            "POST",
            "/api/v1/users",
            Some(ADMIN_TOKEN),
            Some(json!({
                "name": "李四",
                "email": "zhangsan@example.com",
                "provider_ids": [provider_a_id.clone()]
            })),
        ),
    )
    .await;
    assert_eq!(duplicate_email.status, StatusCode::CONFLICT);

    let invalid_email = send(
        &app.router,
        admin_request(
            "POST",
            "/api/v1/users",
            Some(ADMIN_TOKEN),
            Some(json!({"name": "李四", "email": "not-an-email"})),
        ),
    )
    .await;
    assert_eq!(invalid_email.status, StatusCode::BAD_REQUEST);

    let unknown_org = send(
        &app.router,
        admin_request(
            "POST",
            "/api/v1/users",
            Some(ADMIN_TOKEN),
            Some(json!({
                "name": "李四",
                "email": "lisi@example.com",
                "organization_id": "missing-org"
            })),
        ),
    )
    .await;
    assert_eq!(unknown_org.status, StatusCode::BAD_REQUEST);
    assert!(
        unknown_org.text().contains("所属组织不存在"),
        "expected sanitized validation message"
    );

    // Application create + org/owner links + duplicate name check.
    let app_created = send(
        &app.router,
        admin_request(
            "POST",
            "/api/v1/applications",
            Some(ADMIN_TOKEN),
            Some(json!({
                "name": "Support Bot",
                "description": "智能客服应用",
                "organization_id": org_id.clone(),
                "owner_id": user_id.clone(),
                "enabled": true,
                "provider_ids": [provider_b_id.clone()]
            })),
        ),
    )
    .await;
    assert_eq!(
        app_created.status,
        StatusCode::CREATED,
        "create application failed: {}",
        app_created.text()
    );
    let application = app_created.json();
    let application_id = application["id"]
        .as_str()
        .expect("application id")
        .to_owned();
    let application_api_key = application["api_key"]
        .as_str()
        .expect("application one-time key")
        .to_owned();
    assert!(application_api_key.starts_with("gw_"));
    assert_ne!(application_api_key, user_api_key);
    assert_ne!(application_api_key, org_api_key);
    assert_eq!(application["organization_id"], org_id.as_str());
    assert_eq!(application["organization_name"], "平台研发部");
    assert_eq!(application["owner_id"], user_id.as_str());
    assert_eq!(application["owner_name"], "张三");
    assert_eq!(application["provider_ids"], json!([provider_b_id.clone()]));

    let duplicate_app_name = send(
        &app.router,
        admin_request(
            "POST",
            "/api/v1/applications",
            Some(ADMIN_TOKEN),
            Some(json!({
                "name": "support bot",
                "provider_ids": [provider_a_id.clone()]
            })),
        ),
    )
    .await;
    assert_eq!(duplicate_app_name.status, StatusCode::CONFLICT);

    // List + get endpoints.
    let org_list = send(
        &app.router,
        admin_request("GET", "/api/v1/organizations", Some(ADMIN_TOKEN), None),
    )
    .await;
    assert_eq!(org_list.status, StatusCode::OK);
    let org_list_json = org_list.json();
    assert_eq!(org_list_json["total"], 1);
    assert_eq!(org_list_json["items"][0]["id"], org_id.as_str());
    assert_eq!(org_list_json["items"][0]["api_key"], Value::Null);
    assert!(org_list_json["items"][0]["api_key_masked"].is_string());
    assert_eq!(
        sorted_strings(&org_list_json["items"][0]["provider_ids"]),
        sorted_strings(&json!([provider_a_id.clone(), provider_b_id.clone()]))
    );

    let user_list = send(
        &app.router,
        admin_request("GET", "/api/v1/users", Some(ADMIN_TOKEN), None),
    )
    .await;
    assert_eq!(user_list.status, StatusCode::OK);
    assert_eq!(user_list.json()["total"], 1);
    assert_eq!(user_list.json()["items"][0]["api_key"], Value::Null);
    assert_eq!(
        user_list.json()["items"][0]["organization_name"],
        "平台研发部"
    );

    let app_list = send(
        &app.router,
        admin_request("GET", "/api/v1/applications", Some(ADMIN_TOKEN), None),
    )
    .await;
    assert_eq!(app_list.status, StatusCode::OK);
    assert_eq!(app_list.json()["total"], 1);
    assert_eq!(app_list.json()["items"][0]["api_key"], Value::Null);
    assert_eq!(app_list.json()["items"][0]["owner_name"], "张三");

    let org_get = send(
        &app.router,
        admin_request(
            "GET",
            &format!("/api/v1/organizations/{org_id}"),
            Some(ADMIN_TOKEN),
            None,
        ),
    )
    .await;
    assert_eq!(org_get.status, StatusCode::OK);
    assert_eq!(org_get.json()["code"], "rd-01");

    // Update organization and observe resolved names in dependent resources.
    let org_updated = send(
        &app.router,
        admin_request(
            "PUT",
            &format!("/api/v1/organizations/{org_id}"),
            Some(ADMIN_TOKEN),
            Some(json!({
                "name": "平台架构部",
                "code": "rd-01",
                "description": "更新说明",
                "enabled": false,
                "provider_ids": [provider_b_id.clone()]
            })),
        ),
    )
    .await;
    assert_eq!(org_updated.status, StatusCode::OK);
    assert_eq!(org_updated.json()["name"], "平台架构部");
    assert_eq!(org_updated.json()["enabled"], false);
    assert_eq!(org_updated.json()["api_key"], Value::Null);
    assert_eq!(
        org_updated.json()["provider_ids"],
        json!([provider_b_id.clone()])
    );

    let org_update_missing_provider = send(
        &app.router,
        admin_request(
            "PUT",
            &format!("/api/v1/organizations/{org_id}"),
            Some(ADMIN_TOKEN),
            Some(json!({
                "name": "平台架构部",
                "code": "rd-01",
                "provider_ids": []
            })),
        ),
    )
    .await;
    assert_eq!(org_update_missing_provider.status, StatusCode::BAD_REQUEST);

    let user_after_org_update = send(
        &app.router,
        admin_request(
            "GET",
            &format!("/api/v1/users/{user_id}"),
            Some(ADMIN_TOKEN),
            None,
        ),
    )
    .await;
    assert_eq!(
        user_after_org_update.json()["organization_name"],
        "平台架构部"
    );

    let user_updated = send(
        &app.router,
        admin_request(
            "PUT",
            &format!("/api/v1/users/{user_id}"),
            Some(ADMIN_TOKEN),
            Some(json!({
                "name": "张三丰",
                "email": "zhangsan@example.com",
                "phone": "13900000000",
                "role": "成员",
                "organization_id": org_id.clone(),
                "enabled": false,
                "provider_ids": [provider_a_id.clone(), provider_b_id.clone()]
            })),
        ),
    )
    .await;
    assert_eq!(user_updated.status, StatusCode::OK);
    assert_eq!(user_updated.json()["name"], "张三丰");
    assert_eq!(user_updated.json()["role"], "成员");
    assert_eq!(user_updated.json()["enabled"], false);
    assert_eq!(
        sorted_strings(&user_updated.json()["provider_ids"]),
        sorted_strings(&json!([provider_a_id.clone(), provider_b_id.clone()]))
    );

    let application_updated = send(
        &app.router,
        admin_request(
            "PUT",
            &format!("/api/v1/applications/{application_id}"),
            Some(ADMIN_TOKEN),
            Some(json!({
                "name": "Support Bot Pro",
                "description": "升级版客服应用",
                "organization_id": org_id.clone(),
                "owner_id": user_id.clone(),
                "enabled": true,
                "provider_ids": [provider_a_id.clone()]
            })),
        ),
    )
    .await;
    assert_eq!(application_updated.status, StatusCode::OK);
    assert_eq!(application_updated.json()["name"], "Support Bot Pro");
    assert_eq!(
        application_updated.json()["provider_ids"],
        json!([provider_a_id.clone()])
    );
    assert_eq!(
        application_updated.json()["organization_name"],
        "平台架构部"
    );
    assert_eq!(application_updated.json()["owner_name"], "张三丰");

    // Deleting an organization clears references on users and applications.
    let org_deleted = send(
        &app.router,
        admin_request(
            "DELETE",
            &format!("/api/v1/organizations/{org_id}"),
            Some(ADMIN_TOKEN),
            None,
        ),
    )
    .await;
    assert_eq!(org_deleted.status, StatusCode::NO_CONTENT);

    let user_after_org_delete = send(
        &app.router,
        admin_request(
            "GET",
            &format!("/api/v1/users/{user_id}"),
            Some(ADMIN_TOKEN),
            None,
        ),
    )
    .await;
    assert_eq!(user_after_org_delete.status, StatusCode::OK);
    assert_eq!(user_after_org_delete.json()["organization_id"], Value::Null);
    assert_eq!(
        user_after_org_delete.json()["organization_name"],
        Value::Null
    );

    // Deleting a user clears the application's owner reference.
    let user_deleted = send(
        &app.router,
        admin_request(
            "DELETE",
            &format!("/api/v1/users/{user_id}"),
            Some(ADMIN_TOKEN),
            None,
        ),
    )
    .await;
    assert_eq!(user_deleted.status, StatusCode::NO_CONTENT);

    let app_after_owner_delete = send(
        &app.router,
        admin_request(
            "GET",
            &format!("/api/v1/applications/{application_id}"),
            Some(ADMIN_TOKEN),
            None,
        ),
    )
    .await;
    assert_eq!(app_after_owner_delete.status, StatusCode::OK);
    assert_eq!(
        app_after_owner_delete.json()["organization_id"],
        Value::Null
    );
    assert_eq!(
        app_after_owner_delete.json()["organization_name"],
        Value::Null
    );
    assert_eq!(app_after_owner_delete.json()["owner_id"], Value::Null);
    assert_eq!(app_after_owner_delete.json()["owner_name"], Value::Null);

    let app_deleted = send(
        &app.router,
        admin_request(
            "DELETE",
            &format!("/api/v1/applications/{application_id}"),
            Some(ADMIN_TOKEN),
            None,
        ),
    )
    .await;
    assert_eq!(app_deleted.status, StatusCode::NO_CONTENT);

    let missing_app = send(
        &app.router,
        admin_request(
            "GET",
            &format!("/api/v1/applications/{application_id}"),
            Some(ADMIN_TOKEN),
            None,
        ),
    )
    .await;
    assert_eq!(missing_app.status, StatusCode::NOT_FOUND);
    assert_eq!(missing_app.json()["error"]["code"], "not_found");

    let delete_missing = send(
        &app.router,
        admin_request(
            "DELETE",
            &format!("/api/v1/organizations/{org_id}"),
            Some(ADMIN_TOKEN),
            None,
        ),
    )
    .await;
    assert_eq!(delete_missing.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn directory_generated_keys_scope_data_plane_and_respect_enabled_state() {
    let app = app().await;
    let upstream_a = MockServer::start().await;
    let upstream_b = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .and(header_matcher(
            "authorization",
            format!("Bearer {UPSTREAM_KEY}"),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "chatcmpl-scoped",
            "object": "chat.completion",
            "created": 1766000000,
            "model": "model-b",
            "choices": [{
                "index": 0,
                "message": {"role": "assistant", "content": "from provider b"},
                "finish_reason": "stop"
            }],
            "usage": {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2}
        })))
        .expect(1)
        .mount(&upstream_b)
        .await;

    let provider_a = create_provider(
        &app.router,
        provider_payload(
            "Scoped Provider A",
            &format!("{}/v1", upstream_a.uri()),
            &["model-a"],
        ),
    )
    .await;
    let provider_a_id = provider_a["id"].as_str().expect("provider a id").to_owned();
    let provider_b = create_provider(
        &app.router,
        provider_payload(
            "Scoped Provider B",
            &format!("{}/v1", upstream_b.uri()),
            &["model-b"],
        ),
    )
    .await;
    let provider_b_id = provider_b["id"].as_str().expect("provider b id").to_owned();

    let org_created = send(
        &app.router,
        admin_request(
            "POST",
            "/api/v1/organizations",
            Some(ADMIN_TOKEN),
            Some(json!({
                "name": "Key Org",
                "code": "key-org",
                "provider_ids": [provider_a_id.clone()]
            })),
        ),
    )
    .await;
    assert_eq!(org_created.status, StatusCode::CREATED);
    let org = org_created.json();
    let org_id = org["id"].as_str().expect("org id").to_owned();
    let org_key = org["api_key"].as_str().expect("org key").to_owned();

    let user_created = send(
        &app.router,
        admin_request(
            "POST",
            "/api/v1/users",
            Some(ADMIN_TOKEN),
            Some(json!({
                "name": "Key User",
                "email": "key-user@example.com",
                "provider_ids": [provider_a_id.clone(), provider_b_id.clone()]
            })),
        ),
    )
    .await;
    assert_eq!(user_created.status, StatusCode::CREATED);
    let user = user_created.json();
    let user_key = user["api_key"].as_str().expect("user key").to_owned();

    let app_created = send(
        &app.router,
        admin_request(
            "POST",
            "/api/v1/applications",
            Some(ADMIN_TOKEN),
            Some(json!({
                "name": "Key App",
                "provider_ids": [provider_b_id.clone()]
            })),
        ),
    )
    .await;
    assert_eq!(app_created.status, StatusCode::CREATED);
    let application = app_created.json();
    let app_key = application["api_key"].as_str().expect("app key").to_owned();

    // Every generated key is independent and accepted by the data plane.
    assert_ne!(org_key, user_key);
    assert_ne!(org_key, app_key);
    assert_ne!(user_key, app_key);

    for (key, expected) in [
        (&org_key, vec!["model-a"]),
        (&app_key, vec!["model-b"]),
        (&user_key, vec!["model-b", "model-a"]),
    ] {
        let models = send(
            &app.router,
            gateway_request("GET", "/v1/models", Some(key), None),
        )
        .await;
        assert_eq!(
            models.status,
            StatusCode::OK,
            "models failed: {}",
            models.text()
        );
        let ids: Vec<String> = models.json()["data"]
            .as_array()
            .expect("model data")
            .iter()
            .map(|item| item["id"].as_str().expect("model id").to_owned())
            .collect();
        assert_eq!(ids, expected);
    }

    let invalid_key = send(
        &app.router,
        gateway_request("GET", "/v1/models", Some("gw_not-a-real-key"), None),
    )
    .await;
    assert_eq!(invalid_key.status, StatusCode::UNAUTHORIZED);

    let missing_key = send(
        &app.router,
        gateway_request("GET", "/v1/models", None, None),
    )
    .await;
    assert_eq!(missing_key.status, StatusCode::UNAUTHORIZED);

    // A scoped key cannot route to a model owned by an unassociated provider.
    let forbidden_route = send(
        &app.router,
        gateway_request(
            "POST",
            "/v1/chat/completions",
            Some(&org_key),
            Some(json!({
                "model": "model-b",
                "messages": [{"role": "user", "content": "Hi"}]
            })),
        ),
    )
    .await;
    assert_eq!(forbidden_route.status, StatusCode::NOT_FOUND);
    assert_eq!(forbidden_route.json()["error"]["code"], "model_not_found");

    let allowed_route = send(
        &app.router,
        gateway_request(
            "POST",
            "/v1/chat/completions",
            Some(&app_key),
            Some(json!({
                "model": "model-b",
                "messages": [{"role": "user", "content": "Hi"}]
            })),
        ),
    )
    .await;
    assert_eq!(allowed_route.status, StatusCode::OK);
    assert_eq!(
        allowed_route.json()["choices"][0]["message"]["content"],
        "from provider b"
    );

    // Disabling the resource immediately revokes its generated key.
    let disabled = send(
        &app.router,
        admin_request(
            "PUT",
            &format!("/api/v1/organizations/{org_id}"),
            Some(ADMIN_TOKEN),
            Some(json!({
                "name": "Key Org",
                "code": "key-org",
                "enabled": false,
                "provider_ids": [provider_a_id.clone()]
            })),
        ),
    )
    .await;
    assert_eq!(disabled.status, StatusCode::OK);
    let revoked = send(
        &app.router,
        gateway_request("GET", "/v1/models", Some(&org_key), None),
    )
    .await;
    assert_eq!(revoked.status, StatusCode::UNAUTHORIZED);

    let reenabled = send(
        &app.router,
        admin_request(
            "PUT",
            &format!("/api/v1/organizations/{org_id}"),
            Some(ADMIN_TOKEN),
            Some(json!({
                "name": "Key Org",
                "code": "key-org",
                "enabled": true,
                "provider_ids": [provider_b_id.clone()]
            })),
        ),
    )
    .await;
    assert_eq!(reenabled.status, StatusCode::OK);
    let reselected = send(
        &app.router,
        gateway_request("GET", "/v1/models", Some(&org_key), None),
    )
    .await;
    assert_eq!(reselected.status, StatusCode::OK);
    let ids: Vec<String> = reselected.json()["data"]
        .as_array()
        .expect("model data")
        .iter()
        .map(|item| item["id"].as_str().expect("model id").to_owned())
        .collect();
    assert_eq!(ids, vec!["model-b"]);
}

// ---------------------------------------------------------------------------
// MCP registry, catalog and unified Streamable HTTP endpoint
// ---------------------------------------------------------------------------

struct MockMcp {
    tools: Vec<Value>,
}

impl Respond for MockMcp {
    fn respond(&self, request: &wiremock::Request) -> ResponseTemplate {
        let body: Value = serde_json::from_slice(&request.body).unwrap_or(Value::Null);
        let id = body.get("id").cloned().unwrap_or(Value::Null);
        let method_name = body.get("method").and_then(Value::as_str).unwrap_or("");
        match method_name {
            "initialize" => ResponseTemplate::new(200).set_body_json(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": "2025-03-26",
                    "capabilities": { "tools": { "listChanged": false } },
                    "serverInfo": { "name": "mock-mcp", "version": "1.0.0" }
                }
            })),
            "notifications/initialized" => ResponseTemplate::new(202),
            "tools/list" => ResponseTemplate::new(200).set_body_json(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": { "tools": &self.tools }
            })),
            "tools/call" => {
                let name = body
                    .pointer("/params/name")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if name == "fail" {
                    return ResponseTemplate::new(500).set_body_string(LEAK_MARKER);
                }
                if name == "soft-fail" {
                    return ResponseTemplate::new(200).set_body_json(json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "content": [{ "type": "text", "text": "tool failed" }],
                            "isError": true
                        }
                    }));
                }
                let arguments = body
                    .pointer("/params/arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                ResponseTemplate::new(200).set_body_json(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "content": [{
                            "type": "text",
                            "text": format!("mock:{name}:{}", arguments["text"].as_str().unwrap_or(""))
                        }],
                        "isError": false
                    }
                }))
            }
            _ => ResponseTemplate::new(200).set_body_json(json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32601, "message": "Method not found" }
            })),
        }
    }
}

fn mcp_tool_def(name: &str, description: &str) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": {
            "type": "object",
            "properties": { "text": { "type": "string" } }
        }
    })
}

async fn mount_mcp(server: &MockServer, endpoint: &str, token: &str, tools: Vec<Value>) {
    Mock::given(method("POST"))
        .and(path(endpoint))
        .and(header_matcher("authorization", format!("Bearer {token}")))
        .respond_with(MockMcp { tools })
        .mount(server)
        .await;
}

async fn create_mcp_server(router: &Router, body: Value) -> Value {
    let response = send(
        router,
        admin_request("POST", "/api/v1/mcp/servers", Some(ADMIN_TOKEN), Some(body)),
    )
    .await;
    assert_eq!(
        response.status,
        StatusCode::CREATED,
        "create MCP server failed: {}",
        response.text()
    );
    response.json()
}

#[tokio::test]
async fn mcp_server_admin_crud_masks_tokens_discovers_and_refreshes_tools() {
    let app = app().await;
    let upstream = MockServer::start().await;
    let failing_upstream = MockServer::start().await;
    let original_token = "mcp-upstream-token";
    let rotated_token = "rotated-mcp-token-5678";
    mount_mcp(
        &upstream,
        "/mcp",
        original_token,
        vec![
            json!({
                "name": "search",
                "title": "Web Search",
                "description": "Search docs",
                "inputSchema": {
                    "type": "object",
                    "properties": { "text": { "type": "string" } },
                    "required": ["text"]
                },
                "annotations": { "readOnlyHint": true }
            }),
            mcp_tool_def("echo", "Echo input"),
        ],
    )
    .await;
    mount_mcp(
        &upstream,
        "/mcp",
        rotated_token,
        vec![mcp_tool_def("echo", "Echo input")],
    )
    .await;

    // Failing upstream: initialize succeeds but tools/list fails with a secret body.
    Mock::given(method("POST"))
        .and(path("/mcp"))
        .respond_with(|request: &wiremock::Request| {
            let body: Value = serde_json::from_slice(&request.body).unwrap_or(Value::Null);
            let id = body.get("id").cloned().unwrap_or(Value::Null);
            match body.get("method").and_then(Value::as_str).unwrap_or("") {
                "initialize" => ResponseTemplate::new(200).set_body_json(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": { "protocolVersion": "2025-03-26", "capabilities": {} }
                })),
                "notifications/initialized" => ResponseTemplate::new(202),
                _ => ResponseTemplate::new(500).set_body_string(LEAK_MARKER),
            }
        })
        .mount(&failing_upstream)
        .await;

    let created = create_mcp_server(
        &app.router,
        json!({
            "name": "Docs-Hub",
            "description": "Documentation tools",
            "url": format!("{}/mcp", upstream.uri()),
            "auth_token": original_token,
            "enabled": true,
            "timeout_secs": 20
        }),
    )
    .await;
    let id = created["id"].as_str().expect("MCP server id").to_owned();
    assert_eq!(created["name"], "docs-hub");
    assert_eq!(created["description"], "Documentation tools");
    assert_eq!(created["url"], format!("{}/mcp", upstream.uri()));
    assert_eq!(created["enabled"], true);
    assert_eq!(created["timeout_secs"], 20);
    assert_eq!(created["auth_token_masked"], "••••••••oken");
    assert_eq!(created["tools"].as_array().unwrap().len(), 2);
    assert_eq!(created["tools"][0]["name"], "search");
    assert_eq!(created["tools"][0]["title"], "Web Search");
    assert!(created["tools_refreshed_at"].is_string());
    let created_text = created.to_string();
    assert!(!created_text.contains(original_token));
    assert!(created.get("auth_token").is_none());

    let listed = send(
        &app.router,
        admin_request("GET", "/api/v1/mcp/servers", Some(ADMIN_TOKEN), None),
    )
    .await;
    assert_eq!(listed.status, StatusCode::OK);
    assert_eq!(listed.json()["total"], 1);
    assert_eq!(listed.json()["items"][0]["id"], id);

    let fetched = send(
        &app.router,
        admin_request(
            "GET",
            &format!("/api/v1/mcp/servers/{id}"),
            Some(ADMIN_TOKEN),
            None,
        ),
    )
    .await;
    assert_eq!(fetched.status, StatusCode::OK);
    assert_eq!(fetched.json()["auth_token_masked"], "••••••••oken");

    let admin_tools = send(
        &app.router,
        admin_request("GET", "/api/v1/mcp/tools", Some(ADMIN_TOKEN), None),
    )
    .await;
    assert_eq!(admin_tools.status, StatusCode::OK);
    assert_eq!(admin_tools.json()["total"], 2);
    assert_eq!(admin_tools.json()["items"][0]["server_id"], id);
    assert_eq!(admin_tools.json()["items"][0]["server_name"], "docs-hub");
    assert_eq!(admin_tools.json()["items"][0]["name"], "search");
    assert_eq!(
        admin_tools.json()["items"][0]["exposed_name"],
        "docs-hub__search"
    );
    assert_eq!(
        admin_tools.json()["items"][0]["annotations"]["readOnlyHint"],
        true
    );

    let filtered_empty = send(
        &app.router,
        admin_request(
            "GET",
            "/api/v1/mcp/tools?server_id=missing",
            Some(ADMIN_TOKEN),
            None,
        ),
    )
    .await;
    assert_eq!(filtered_empty.json()["total"], 0);
    let filtered_id = send(
        &app.router,
        admin_request(
            "GET",
            &format!("/api/v1/mcp/tools?server_id={id}"),
            Some(ADMIN_TOKEN),
            None,
        ),
    )
    .await;
    assert_eq!(filtered_id.json()["total"], 2);

    // Saved connectivity test.
    let tested = send(
        &app.router,
        admin_request(
            "POST",
            &format!("/api/v1/mcp/servers/{id}/test"),
            Some(ADMIN_TOKEN),
            None,
        ),
    )
    .await;
    assert_eq!(tested.status, StatusCode::OK);
    assert_eq!(tested.json()["ok"], true);
    assert_eq!(tested.json()["tool_count"], 2);
    assert_eq!(tested.json()["tools"][0]["name"], "search");
    assert!(tested.json()["message"].as_str().unwrap().contains("2"));

    // Draft test reusing the stored token when no token is supplied.
    let draft_reuse = send(
        &app.router,
        admin_request(
            "POST",
            "/api/v1/mcp/test",
            Some(ADMIN_TOKEN),
            Some(json!({
                "url": format!("{}/mcp", upstream.uri()),
                "mcp_server_id": id,
                "timeout_secs": 10
            })),
        ),
    )
    .await;
    assert_eq!(draft_reuse.status, StatusCode::OK);
    assert_eq!(draft_reuse.json()["ok"], true);
    let draft_new = send(
        &app.router,
        admin_request(
            "POST",
            "/api/v1/mcp/test",
            Some(ADMIN_TOKEN),
            Some(json!({
                "url": format!("{}/mcp", upstream.uri()),
                "auth_token": original_token,
                "timeout_secs": 10
            })),
        ),
    )
    .await;
    assert_eq!(draft_new.status, StatusCode::OK);
    assert_eq!(draft_new.json()["ok"], true);

    // Update without auth_token keeps the stored token and cached tools.
    let updated = send(
        &app.router,
        admin_request(
            "PUT",
            &format!("/api/v1/mcp/servers/{id}"),
            Some(ADMIN_TOKEN),
            Some(json!({
                "name": "docs-hub",
                "description": "Updated description",
                "url": format!("{}/mcp", upstream.uri()),
                "enabled": true,
                "timeout_secs": 30
            })),
        ),
    )
    .await;
    assert_eq!(updated.status, StatusCode::OK, "{}", updated.text());
    assert_eq!(updated.json()["description"], "Updated description");
    assert_eq!(updated.json()["auth_token_masked"], "••••••••oken");
    assert_eq!(updated.json()["tools"].as_array().unwrap().len(), 2);
    assert_eq!(updated.json()["timeout_secs"], 30);

    // Rotating the token clears cached tools and re-discovers with the new token.
    let rotated = send(
        &app.router,
        admin_request(
            "PUT",
            &format!("/api/v1/mcp/servers/{id}"),
            Some(ADMIN_TOKEN),
            Some(json!({
                "name": "docs-hub",
                "description": "Updated description",
                "url": format!("{}/mcp", upstream.uri()),
                "auth_token": rotated_token,
                "enabled": true,
                "timeout_secs": 30
            })),
        ),
    )
    .await;
    assert_eq!(rotated.status, StatusCode::OK, "{}", rotated.text());
    assert_eq!(rotated.json()["auth_token_masked"], "••••••••5678");
    assert_eq!(rotated.json()["tools"].as_array().unwrap().len(), 1);
    assert_eq!(rotated.json()["tools"][0]["name"], "echo");
    assert!(!rotated.text().contains(rotated_token));

    // Explicit refresh re-discovers and persists tools.
    let refreshed = send(
        &app.router,
        admin_request(
            "POST",
            &format!("/api/v1/mcp/servers/{id}/refresh"),
            Some(ADMIN_TOKEN),
            None,
        ),
    )
    .await;
    assert_eq!(refreshed.status, StatusCode::OK, "{}", refreshed.text());
    assert_eq!(refreshed.json()["tools"].as_array().unwrap().len(), 1);

    // Registration succeeds even when discovery fails; failures stay sanitized.
    let failing = create_mcp_server(
        &app.router,
        json!({
            "name": "failing-server",
            "url": format!("{}/mcp", failing_upstream.uri()),
            "enabled": true,
            "timeout_secs": 10
        }),
    )
    .await;
    let failing_id = failing["id"].as_str().expect("failing id").to_owned();
    assert_eq!(failing["tools"].as_array().unwrap().len(), 0);
    assert!(failing["tools_refreshed_at"].is_null());
    assert!(!failing.to_string().contains(LEAK_MARKER));

    let failing_test = send(
        &app.router,
        admin_request(
            "POST",
            &format!("/api/v1/mcp/servers/{failing_id}/test"),
            Some(ADMIN_TOKEN),
            None,
        ),
    )
    .await;
    assert_eq!(failing_test.status, StatusCode::OK);
    assert_eq!(failing_test.json()["ok"], false);
    assert_eq!(failing_test.json()["tool_count"], 0);
    assert_eq!(failing_test.json()["tools"], json!([]));
    assert!(
        failing_test.json()["message"]
            .as_str()
            .unwrap()
            .contains("MCP 服务返回错误")
    );
    assert!(!failing_test.text().contains(LEAK_MARKER));

    let failing_refresh = send(
        &app.router,
        admin_request(
            "POST",
            &format!("/api/v1/mcp/servers/{failing_id}/refresh"),
            Some(ADMIN_TOKEN),
            None,
        ),
    )
    .await;
    assert_eq!(failing_refresh.status, StatusCode::BAD_GATEWAY);
    assert_eq!(failing_refresh.json()["error"]["code"], "upstream_error");
    assert!(!failing_refresh.text().contains(LEAK_MARKER));
    assert!(!failing_refresh.text().contains(&failing_upstream.uri()));

    let failing_draft = send(
        &app.router,
        admin_request(
            "POST",
            "/api/v1/mcp/test",
            Some(ADMIN_TOKEN),
            Some(json!({
                "url": format!("{}/mcp", failing_upstream.uri()),
                "timeout_secs": 10
            })),
        ),
    )
    .await;
    assert_eq!(failing_draft.status, StatusCode::OK);
    assert_eq!(failing_draft.json()["ok"], false);
    assert!(!failing_draft.text().contains(LEAK_MARKER));

    // Delete is idempotent-safe: second call returns 404.
    let deleted = send(
        &app.router,
        admin_request(
            "DELETE",
            &format!("/api/v1/mcp/servers/{failing_id}"),
            Some(ADMIN_TOKEN),
            None,
        ),
    )
    .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    let deleted_again = send(
        &app.router,
        admin_request(
            "DELETE",
            &format!("/api/v1/mcp/servers/{failing_id}"),
            Some(ADMIN_TOKEN),
            None,
        ),
    )
    .await;
    assert_eq!(deleted_again.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn mcp_server_tool_test_call_uses_stored_token_and_sanitizes_failures() {
    let app = app().await;
    let upstream = MockServer::start().await;
    let token = "mcp-tool-test-token-1234";
    mount_mcp(
        &upstream,
        "/mcp",
        token,
        vec![
            mcp_tool_def("echo", "Echo input"),
            mcp_tool_def("fail", "Always fails upstream"),
            mcp_tool_def("soft-fail", "Returns isError=true"),
        ],
    )
    .await;

    let created = create_mcp_server(
        &app.router,
        json!({
            "name": "tool-lab",
            "url": format!("{}/mcp", upstream.uri()),
            "auth_token": token,
            "timeout_secs": 15
        }),
    )
    .await;
    let id = created["id"].as_str().expect("MCP server id").to_owned();
    let call_uri = format!("/api/v1/mcp/servers/{id}/tools/call");

    // The stored bearer token is attached automatically to the upstream call.
    let ok = send(
        &app.router,
        admin_request(
            "POST",
            &call_uri,
            Some(ADMIN_TOKEN),
            Some(json!({
                "name": "echo",
                "arguments": { "text": "hello" }
            })),
        ),
    )
    .await;
    assert_eq!(ok.status, StatusCode::OK, "{}", ok.text());
    assert_eq!(ok.json()["ok"], true);
    assert_eq!(ok.json()["result"]["content"][0]["text"], "mock:echo:hello");
    assert!(ok.json()["latency_ms"].is_number());
    assert!(ok.json()["message"].as_str().unwrap().contains("成功"));
    assert!(!ok.text().contains(token));
    assert!(ok.json().get("auth_token").is_none());

    // Omitted arguments default to an empty object.
    let default_args = send(
        &app.router,
        admin_request(
            "POST",
            &call_uri,
            Some(ADMIN_TOKEN),
            Some(json!({ "name": "echo" })),
        ),
    )
    .await;
    assert_eq!(
        default_args.status,
        StatusCode::OK,
        "{}",
        default_args.text()
    );
    assert_eq!(default_args.json()["ok"], true);
    assert_eq!(
        default_args.json()["result"]["content"][0]["text"],
        "mock:echo:"
    );

    // Upstream failures are mapped to a sanitized 200 response.
    let failed = send(
        &app.router,
        admin_request(
            "POST",
            &call_uri,
            Some(ADMIN_TOKEN),
            Some(json!({ "name": "fail", "arguments": {} })),
        ),
    )
    .await;
    assert_eq!(failed.status, StatusCode::OK, "{}", failed.text());
    assert_eq!(failed.json()["ok"], false);
    assert!(failed.json()["result"].is_null());
    assert!(
        failed.json()["message"]
            .as_str()
            .unwrap()
            .contains("调用失败")
    );
    assert!(!failed.text().contains(LEAK_MARKER));
    assert!(!failed.text().contains(&upstream.uri()));

    // A JSON-RPC success carrying isError=true is surfaced without hiding the result.
    let soft_failed = send(
        &app.router,
        admin_request(
            "POST",
            &call_uri,
            Some(ADMIN_TOKEN),
            Some(json!({ "name": "soft-fail", "arguments": {} })),
        ),
    )
    .await;
    assert_eq!(soft_failed.status, StatusCode::OK, "{}", soft_failed.text());
    assert_eq!(soft_failed.json()["ok"], true);
    assert_eq!(soft_failed.json()["result"]["isError"], true);
    assert!(
        soft_failed.json()["message"]
            .as_str()
            .unwrap()
            .contains("错误结果")
    );

    // Unknown tools, empty names and non-object arguments are rejected.
    for payload in [
        json!({ "name": "unknown" }),
        json!({ "name": "   " }),
        json!({ "name": "echo", "arguments": ["not-an-object"] }),
    ] {
        let rejected = send(
            &app.router,
            admin_request("POST", &call_uri, Some(ADMIN_TOKEN), Some(payload)),
        )
        .await;
        assert_eq!(
            rejected.status,
            StatusCode::BAD_REQUEST,
            "{}",
            rejected.text()
        );
        assert_eq!(rejected.json()["error"]["type"], "invalid_request_error");
    }

    // Missing server id returns 404; admin auth is still required.
    let missing = send(
        &app.router,
        admin_request(
            "POST",
            "/api/v1/mcp/servers/missing/tools/call",
            Some(ADMIN_TOKEN),
            Some(json!({ "name": "echo" })),
        ),
    )
    .await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    let unauthorized = send(
        &app.router,
        admin_request("POST", &call_uri, None, Some(json!({ "name": "echo" }))),
    )
    .await;
    assert_eq!(unauthorized.status, StatusCode::UNAUTHORIZED);

    // Rotating the stored token takes effect immediately for tool test calls.
    let rotated_upstream = MockServer::start().await;
    let rotated_token = "rotated-tool-test-token-5678";
    mount_mcp(
        &rotated_upstream,
        "/mcp",
        rotated_token,
        vec![mcp_tool_def("echo", "Echo input")],
    )
    .await;
    let updated = send(
        &app.router,
        admin_request(
            "PUT",
            &format!("/api/v1/mcp/servers/{id}"),
            Some(ADMIN_TOKEN),
            Some(json!({
                "name": "tool-lab",
                "url": format!("{}/mcp", rotated_upstream.uri()),
                "auth_token": rotated_token,
                "timeout_secs": 15
            })),
        ),
    )
    .await;
    assert_eq!(updated.status, StatusCode::OK, "{}", updated.text());
    assert_eq!(updated.json()["auth_token_masked"], "••••••••5678");
    assert!(!updated.text().contains(rotated_token));
    assert!(!updated.text().contains(token));

    let rotated_call = send(
        &app.router,
        admin_request(
            "POST",
            &call_uri,
            Some(ADMIN_TOKEN),
            Some(json!({
                "name": "echo",
                "arguments": { "text": "after-rotation" }
            })),
        ),
    )
    .await;
    assert_eq!(
        rotated_call.status,
        StatusCode::OK,
        "{}",
        rotated_call.text()
    );
    assert_eq!(rotated_call.json()["ok"], true);
    assert_eq!(
        rotated_call.json()["result"]["content"][0]["text"],
        "mock:echo:after-rotation"
    );
    assert!(!rotated_call.text().contains(rotated_token));
}

#[tokio::test]
async fn mcp_server_rejects_invalid_inputs_unknown_ids_and_requires_admin_token() {
    let app = app().await;
    let upstream = MockServer::start().await;
    let valid_url = format!("{}/mcp", upstream.uri());

    // Auth required on admin MCP endpoints.
    let missing_admin = send(
        &app.router,
        admin_request("GET", "/api/v1/mcp/servers", None, None),
    )
    .await;
    assert_eq!(missing_admin.status, StatusCode::UNAUTHORIZED);
    let missing_admin_tools = send(
        &app.router,
        admin_request("GET", "/api/v1/mcp/tools", None, None),
    )
    .await;
    assert_eq!(missing_admin_tools.status, StatusCode::UNAUTHORIZED);

    // Invalid bodies and fields.
    for (payload, label) in [
        (
            json!({"name": "bad_name", "url": valid_url}),
            "underscore in name",
        ),
        (
            json!({"name": "-leading", "url": valid_url}),
            "leading hyphen",
        ),
        (
            json!({"name": "中文名", "url": valid_url}),
            "non ascii name",
        ),
        (
            json!({"name": "a".repeat(65), "url": valid_url}),
            "name too long",
        ),
        (
            json!({"name": "valid-name", "url": "ftp://example.com/mcp"}),
            "unsupported scheme",
        ),
        (
            json!({"name": "valid-name", "url": "https://user:pass@example.com/mcp"}),
            "embedded credentials",
        ),
        (
            json!({"name": "valid-name", "url": "https://example.com/mcp?x=1"}),
            "query string",
        ),
        (
            json!({"name": "valid-name", "url": valid_url, "timeout_secs": 0}),
            "zero timeout",
        ),
        (
            json!({"name": "valid-name", "url": valid_url, "timeout_secs": 601}),
            "timeout too large",
        ),
        (
            json!({"name": "valid-name", "url": valid_url, "auth_token": "bad token"}),
            "whitespace in token",
        ),
        (
            json!({
                "name": "valid-name",
                "url": valid_url,
                "description": "x".repeat(501)
            }),
            "description too long",
        ),
    ] {
        let response = send(
            &app.router,
            admin_request(
                "POST",
                "/api/v1/mcp/servers",
                Some(ADMIN_TOKEN),
                Some(payload),
            ),
        )
        .await;
        assert_eq!(
            response.status,
            StatusCode::BAD_REQUEST,
            "{label}: {}",
            response.text()
        );
        assert_eq!(response.json()["error"]["type"], "invalid_request_error");
    }
    let invalid_json = send(
        &app.router,
        admin_request(
            "POST",
            "/api/v1/mcp/servers",
            Some(ADMIN_TOKEN),
            Some(json!(["not-an-object"])),
        ),
    )
    .await;
    assert_eq!(invalid_json.status, StatusCode::BAD_REQUEST);

    // Missing resources.
    for (method, uri) in [
        ("GET", "/api/v1/mcp/servers/missing"),
        ("PUT", "/api/v1/mcp/servers/missing"),
        ("DELETE", "/api/v1/mcp/servers/missing"),
        ("POST", "/api/v1/mcp/servers/missing/refresh"),
        ("POST", "/api/v1/mcp/servers/missing/test"),
    ] {
        let body = (method == "PUT").then(|| json!({"name": "valid-name", "url": valid_url}));
        let response = send(
            &app.router,
            admin_request(method, uri, Some(ADMIN_TOKEN), body),
        )
        .await;
        assert_eq!(
            response.status,
            StatusCode::NOT_FOUND,
            "{method} {uri}: {}",
            response.text()
        );
    }

    // Draft test referencing a missing server with no token returns 404.
    let missing_ref = send(
        &app.router,
        admin_request(
            "POST",
            "/api/v1/mcp/test",
            Some(ADMIN_TOKEN),
            Some(json!({"url": valid_url, "mcp_server_id": "missing"})),
        ),
    )
    .await;
    assert_eq!(missing_ref.status, StatusCode::NOT_FOUND);

    // Duplicate name (case-insensitive, after normalization) returns 409.
    let created = create_mcp_server(
        &app.router,
        json!({"name": "Dup-Server", "url": valid_url, "timeout_secs": 5}),
    )
    .await;
    assert_eq!(created["name"], "dup-server");
    let duplicate = send(
        &app.router,
        admin_request(
            "POST",
            "/api/v1/mcp/servers",
            Some(ADMIN_TOKEN),
            Some(json!({"name": "DUP-SERVER", "url": valid_url})),
        ),
    )
    .await;
    assert_eq!(duplicate.status, StatusCode::CONFLICT);
    assert_eq!(duplicate.json()["error"]["code"], "conflict");
    assert!(
        duplicate.json()["error"]["message"]
            .as_str()
            .unwrap()
            .contains("名称")
    );

    // Data plane requires a generated gateway API key.
    let no_key_servers = send(
        &app.router,
        gateway_request("GET", "/v1/mcp/servers", None, None),
    )
    .await;
    assert_eq!(no_key_servers.status, StatusCode::UNAUTHORIZED);
    let bad_key_tools = send(
        &app.router,
        gateway_request("GET", "/v1/mcp/tools", Some("gw_not-a-real-key"), None),
    )
    .await;
    assert_eq!(bad_key_tools.status, StatusCode::UNAUTHORIZED);
    let no_key_rpc = send(
        &app.router,
        gateway_request(
            "POST",
            "/v1/mcp",
            None,
            Some(json!({"jsonrpc": "2.0", "id": 1, "method": "ping"})),
        ),
    )
    .await;
    assert_eq!(no_key_rpc.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn mcp_data_plane_catalog_and_unified_json_rpc_endpoint() {
    let app = app().await;
    let upstream = MockServer::start().await;
    let alpha_token = "alpha-secret-token-1111";
    let beta_token = "beta-secret-token-2222";
    mount_mcp(
        &upstream,
        "/alpha",
        alpha_token,
        vec![
            json!({
                "name": "search",
                "title": "Web Search",
                "description": "Search docs",
                "inputSchema": {
                    "type": "object",
                    "properties": { "text": { "type": "string" } }
                },
                "annotations": { "readOnlyHint": true }
            }),
            mcp_tool_def("echo", "Echo input"),
            mcp_tool_def("fail", "Always fails upstream"),
        ],
    )
    .await;
    mount_mcp(
        &upstream,
        "/beta",
        beta_token,
        vec![mcp_tool_def("secret", "Hidden tool")],
    )
    .await;

    let alpha = create_mcp_server(
        &app.router,
        json!({
            "name": "alpha",
            "description": "Alpha tools",
            "url": format!("{}/alpha", upstream.uri()),
            "auth_token": alpha_token,
            "enabled": true,
            "timeout_secs": 10
        }),
    )
    .await;
    let alpha_id = alpha["id"].as_str().unwrap().to_owned();
    assert_eq!(alpha["tools"].as_array().unwrap().len(), 3);
    let beta = create_mcp_server(
        &app.router,
        json!({
            "name": "beta",
            "description": "Beta tools",
            "url": format!("{}/beta", upstream.uri()),
            "auth_token": beta_token,
            "enabled": false,
            "timeout_secs": 10
        }),
    )
    .await;
    let beta_id = beta["id"].as_str().unwrap().to_owned();
    assert_eq!(beta["tools"].as_array().unwrap().len(), 1);

    let provider = create_provider(
        &app.router,
        provider_payload("dummy", "https://api.example.com/v1", &["demo"]),
    )
    .await;
    let provider_id = provider["id"].as_str().unwrap().to_owned();
    let gateway_key = create_org_key(&app.router, "MCP Org", "mcp-org", &[&provider_id]).await;

    // Public catalog shows only enabled servers and never exposes URLs or tokens.
    let servers = send(
        &app.router,
        gateway_request("GET", "/v1/mcp/servers", Some(&gateway_key), None),
    )
    .await;
    assert_eq!(servers.status, StatusCode::OK);
    assert_eq!(servers.json()["total"], 1);
    assert_eq!(servers.json()["items"][0]["id"], alpha_id);
    assert_eq!(servers.json()["items"][0]["name"], "alpha");
    assert_eq!(servers.json()["items"][0]["description"], "Alpha tools");
    assert_eq!(servers.json()["items"][0]["tool_count"], 3);
    assert!(servers.json()["items"][0].get("url").is_none());
    assert!(
        servers.json()["items"][0]
            .get("auth_token_masked")
            .is_none()
    );
    let servers_text = servers.text();
    assert!(!servers_text.contains(alpha_token));
    assert!(!servers_text.contains(beta_token));
    assert!(!servers_text.contains(&upstream.uri()));

    let tools = send(
        &app.router,
        gateway_request("GET", "/v1/mcp/tools", Some(&gateway_key), None),
    )
    .await;
    assert_eq!(tools.status, StatusCode::OK);
    assert_eq!(tools.json()["total"], 3);
    assert_eq!(tools.json()["items"][0]["exposed_name"], "alpha__search");
    assert_eq!(tools.json()["items"][1]["exposed_name"], "alpha__echo");
    assert_eq!(tools.json()["items"][2]["exposed_name"], "alpha__fail");
    assert!(!tools.text().contains("beta__secret"));
    assert!(!tools.text().contains(beta_token));

    let beta_filtered = send(
        &app.router,
        gateway_request(
            "GET",
            &format!("/v1/mcp/tools?server_id={beta_id}"),
            Some(&gateway_key),
            None,
        ),
    )
    .await;
    assert_eq!(beta_filtered.json()["total"], 0);

    // Unified MCP endpoint: initialize.
    let initialize = send(
        &app.router,
        gateway_request(
            "POST",
            "/v1/mcp",
            Some(&gateway_key),
            Some(json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {
                    "protocolVersion": "2025-03-26",
                    "capabilities": {},
                    "clientInfo": { "name": "test-client", "version": "1.0" }
                }
            })),
        ),
    )
    .await;
    assert_eq!(initialize.status, StatusCode::OK);
    assert_eq!(initialize.json()["jsonrpc"], "2.0");
    assert_eq!(initialize.json()["id"], 1);
    assert_eq!(initialize.json()["result"]["protocolVersion"], "2025-03-26");
    assert!(initialize.json()["result"]["capabilities"]["tools"].is_object());
    assert_eq!(
        initialize.json()["result"]["serverInfo"]["name"],
        "ai-gateway"
    );

    // Notifications return 202 with no body.
    let notification = send(
        &app.router,
        gateway_request(
            "POST",
            "/v1/mcp",
            Some(&gateway_key),
            Some(json!({"jsonrpc": "2.0", "method": "notifications/initialized"})),
        ),
    )
    .await;
    assert_eq!(notification.status, StatusCode::ACCEPTED);
    assert!(notification.body.is_empty());

    // ping with string id.
    let ping = send(
        &app.router,
        gateway_request(
            "POST",
            "/v1/mcp",
            Some(&gateway_key),
            Some(json!({"jsonrpc": "2.0", "id": "ping-1", "method": "ping"})),
        ),
    )
    .await;
    assert_eq!(ping.status, StatusCode::OK);
    assert_eq!(ping.json()["id"], "ping-1");
    assert_eq!(ping.json()["result"], json!({}));

    // tools/list aggregates enabled servers with namespaced tool names.
    let listed = send(
        &app.router,
        gateway_request(
            "POST",
            "/v1/mcp",
            Some(&gateway_key),
            Some(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}})),
        ),
    )
    .await;
    assert_eq!(listed.status, StatusCode::OK);
    let listed_names: Vec<String> = listed.json()["result"]["tools"]
        .as_array()
        .expect("tools array")
        .iter()
        .map(|tool| tool["name"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(
        listed_names,
        vec!["alpha__search", "alpha__echo", "alpha__fail"]
    );
    assert_eq!(listed.json()["result"]["tools"][0]["title"], "Web Search");
    assert_eq!(
        listed.json()["result"]["tools"][0]["annotations"]["readOnlyHint"],
        true
    );
    assert!(listed.json()["result"]["tools"][0]["inputSchema"].is_object());
    assert!(!listed.text().contains("beta__secret"));

    // tools/call routes to the owning upstream with the raw tool name.
    let called = send(
        &app.router,
        gateway_request(
            "POST",
            "/v1/mcp",
            Some(&gateway_key),
            Some(json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "alpha__echo",
                    "arguments": { "text": "hi" }
                }
            })),
        ),
    )
    .await;
    assert_eq!(called.status, StatusCode::OK);
    assert_eq!(
        called.json()["result"]["content"][0]["text"],
        "mock:echo:hi"
    );
    assert_eq!(called.json()["result"]["isError"], false);

    // Unknown / disabled / malformed tool calls return JSON-RPC errors.
    for (params, expected_code) in [
        (json!({"name": "alpha__missing", "arguments": {}}), -32602),
        (json!({"name": "beta__secret", "arguments": {}}), -32602),
        (json!({"name": "search", "arguments": {}}), -32602),
        (
            json!({"name": "alpha__echo", "arguments": "not-object"}),
            -32602,
        ),
        (json!({"arguments": {}}), -32602),
    ] {
        let response = send(
            &app.router,
            gateway_request(
                "POST",
                "/v1/mcp",
                Some(&gateway_key),
                Some(json!({
                    "jsonrpc": "2.0",
                    "id": 4,
                    "method": "tools/call",
                    "params": params
                })),
            ),
        )
        .await;
        assert_eq!(response.status, StatusCode::OK);
        assert_eq!(response.json()["error"]["code"], expected_code);
        assert!(response.json()["error"]["message"].is_string());
    }

    // Upstream failures are sanitized in JSON-RPC errors.
    let failed_call = send(
        &app.router,
        gateway_request(
            "POST",
            "/v1/mcp",
            Some(&gateway_key),
            Some(json!({
                "jsonrpc": "2.0",
                "id": 5,
                "method": "tools/call",
                "params": { "name": "alpha__fail", "arguments": {} }
            })),
        ),
    )
    .await;
    assert_eq!(failed_call.status, StatusCode::OK);
    assert_eq!(failed_call.json()["error"]["code"], -32603);
    assert_eq!(
        failed_call.json()["error"]["message"],
        "MCP upstream returned an error."
    );
    assert!(!failed_call.text().contains(LEAK_MARKER));
    assert!(!failed_call.text().contains(&upstream.uri()));

    // Unknown method and malformed envelopes.
    let unknown_method = send(
        &app.router,
        gateway_request(
            "POST",
            "/v1/mcp",
            Some(&gateway_key),
            Some(json!({"jsonrpc": "2.0", "id": 6, "method": "resources/list"})),
        ),
    )
    .await;
    assert_eq!(unknown_method.status, StatusCode::OK);
    assert_eq!(unknown_method.json()["error"]["code"], -32601);

    let invalid_version = send(
        &app.router,
        gateway_request(
            "POST",
            "/v1/mcp",
            Some(&gateway_key),
            Some(json!({"jsonrpc": "1.0", "id": 7, "method": "ping"})),
        ),
    )
    .await;
    assert_eq!(invalid_version.status, StatusCode::BAD_REQUEST);
    assert_eq!(invalid_version.json()["error"]["code"], -32600);

    let non_object = send(
        &app.router,
        gateway_request(
            "POST",
            "/v1/mcp",
            Some(&gateway_key),
            Some(json!(["not", "an", "object"])),
        ),
    )
    .await;
    assert_eq!(non_object.status, StatusCode::BAD_REQUEST);
    assert_eq!(non_object.json()["error"]["code"], -32600);

    let invalid_body = send(
        &app.router,
        Request::builder()
            .method("POST")
            .uri("/v1/mcp")
            .header(header::AUTHORIZATION, format!("Bearer {gateway_key}"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from("{not-json"))
            .expect("request"),
    )
    .await;
    assert_eq!(invalid_body.status, StatusCode::BAD_REQUEST);
    assert_eq!(invalid_body.json()["error"]["code"], -32700);

    // Disabling the server hides it from the catalog and unified endpoint.
    let disabled = send(
        &app.router,
        admin_request(
            "PUT",
            &format!("/api/v1/mcp/servers/{alpha_id}"),
            Some(ADMIN_TOKEN),
            Some(json!({
                "name": "alpha",
                "description": "Alpha tools",
                "url": format!("{}/alpha", upstream.uri()),
                "enabled": false,
                "timeout_secs": 10
            })),
        ),
    )
    .await;
    assert_eq!(disabled.status, StatusCode::OK, "{}", disabled.text());
    assert_eq!(disabled.json()["enabled"], false);
    assert_eq!(disabled.json()["tools"].as_array().unwrap().len(), 3);

    let hidden_servers = send(
        &app.router,
        gateway_request("GET", "/v1/mcp/servers", Some(&gateway_key), None),
    )
    .await;
    assert_eq!(hidden_servers.json()["total"], 0);
    let hidden_tools = send(
        &app.router,
        gateway_request("GET", "/v1/mcp/tools", Some(&gateway_key), None),
    )
    .await;
    assert_eq!(hidden_tools.json()["total"], 0);
    let hidden_list = send(
        &app.router,
        gateway_request(
            "POST",
            "/v1/mcp",
            Some(&gateway_key),
            Some(json!({"jsonrpc": "2.0", "id": 8, "method": "tools/list"})),
        ),
    )
    .await;
    assert_eq!(hidden_list.json()["result"]["tools"], json!([]));
    let hidden_call = send(
        &app.router,
        gateway_request(
            "POST",
            "/v1/mcp",
            Some(&gateway_key),
            Some(json!({
                "jsonrpc": "2.0",
                "id": 9,
                "method": "tools/call",
                "params": { "name": "alpha__echo", "arguments": { "text": "hi" } }
            })),
        ),
    )
    .await;
    assert_eq!(hidden_call.json()["error"]["code"], -32602);
    assert_eq!(hidden_call.json()["error"]["message"], "Unknown tool");
}

fn a2a_agent_payload(name: &str, url: &str) -> Value {
    json!({
        "name": name,
        "description": "计算用户输入的数据",
        "url": url,
        "version": "1.0.0",
        "protocolVersion": "0.3.0",
        "preferredTransport": "JSONRPC",
        "capabilities": { "streaming": true },
        "defaultInputModes": ["text/plain"],
        "defaultOutputModes": ["text/plain"],
        "skills": [{
            "name": "add",
            "description": "计算两个整数之和",
            "tags": ["math"],
            "examples": ["1 + 2 等于几"]
        }]
    })
}

fn public_json_request(method: &str, uri: &str, body: Option<Value>) -> Request<Body> {
    let mut builder = Request::builder().method(method).uri(uri);
    if body.is_some() {
        builder = builder.header(header::CONTENT_TYPE, "application/json");
    }
    builder
        .body(body.map_or_else(Body::empty, |value| Body::from(value.to_string())))
        .expect("request")
}

#[tokio::test]
async fn a2a_registry_register_heartbeat_discover_unregister() {
    let app = app().await;
    let agent_url = "http://127.0.0.1:5001";
    let encoded_url = "http%3A%2F%2F127.0.0.1%3A5001";

    // Public discovery endpoints start empty and never require an admin token.
    let empty = send(
        &app.router,
        public_json_request("GET", "/registry/agents", None),
    )
    .await;
    assert_eq!(empty.status, StatusCode::OK);
    assert_eq!(empty.json(), json!([]));
    let empty_compat = send(&app.router, public_json_request("GET", "/a2a/agents", None)).await;
    assert_eq!(empty_compat.status, StatusCode::OK);
    assert_eq!(empty_compat.json(), json!({ "agents": [] }));

    // Registering an external agent works without any credentials.
    let registered = send(
        &app.router,
        public_json_request(
            "POST",
            "/registry/register",
            Some(a2a_agent_payload("MathAgent", agent_url)),
        ),
    )
    .await;
    assert_eq!(registered.status, StatusCode::OK, "{}", registered.text());
    assert_eq!(registered.json(), json!({ "success": true }));

    // Discovery returns Python A2A compatible cards with defaults filled in.
    let listed = send(
        &app.router,
        public_json_request("GET", "/registry/agents", None),
    )
    .await;
    assert_eq!(listed.status, StatusCode::OK);
    let listed_json = listed.json();
    let cards = listed_json.as_array().expect("agent card array");
    assert_eq!(cards.len(), 1);
    assert_eq!(cards[0]["name"], "MathAgent");
    assert_eq!(cards[0]["url"], agent_url);
    assert_eq!(cards[0]["protocolVersion"], "0.3.0");
    assert_eq!(cards[0]["preferredTransport"], "JSONRPC");
    assert_eq!(cards[0]["skills"][0]["inputModes"], json!(["text/plain"]));
    assert!(
        cards[0]["skills"][0]["id"]
            .as_str()
            .is_some_and(|id| !id.is_empty()),
        "missing skill ids are generated"
    );

    let compat = send(&app.router, public_json_request("GET", "/a2a/agents", None)).await;
    assert_eq!(compat.json()["agents"].as_array().unwrap().len(), 1);
    let fetched = send(
        &app.router,
        public_json_request("GET", &format!("/registry/agents/{encoded_url}"), None),
    )
    .await;
    assert_eq!(fetched.status, StatusCode::OK, "{}", fetched.text());
    assert_eq!(fetched.json()["name"], "MathAgent");
    let missing_agent = send(
        &app.router,
        public_json_request(
            "GET",
            "/registry/agents/http%3A%2F%2F127.0.0.1%3A9999",
            None,
        ),
    )
    .await;
    assert_eq!(missing_agent.status, StatusCode::NOT_FOUND);
    assert_eq!(missing_agent.json(), json!({ "error": "Agent not found" }));

    // Heartbeat renews registered agents and reports unknown/missing URLs.
    let heartbeat = send(
        &app.router,
        public_json_request(
            "POST",
            "/registry/heartbeat",
            Some(json!({ "url": agent_url })),
        ),
    )
    .await;
    assert_eq!(heartbeat.status, StatusCode::OK);
    assert_eq!(heartbeat.json(), json!({ "success": true }));
    let heartbeat_missing = send(
        &app.router,
        public_json_request("POST", "/registry/heartbeat", Some(json!({}))),
    )
    .await;
    assert_eq!(heartbeat_missing.status, StatusCode::BAD_REQUEST);
    assert_eq!(heartbeat_missing.json()["success"], false);
    assert_eq!(heartbeat_missing.json()["error"], "URL is required");
    let heartbeat_unknown = send(
        &app.router,
        public_json_request(
            "POST",
            "/registry/heartbeat",
            Some(json!({ "url": "http://127.0.0.1:9999" })),
        ),
    )
    .await;
    assert_eq!(heartbeat_unknown.status, StatusCode::NOT_FOUND);
    assert_eq!(heartbeat_unknown.json()["success"], false);
    assert_eq!(heartbeat_unknown.json()["error"], "Agent not registered");

    // Re-registration replaces the card and refreshes last_seen without duplicating.
    let renewed = send(
        &app.router,
        public_json_request(
            "POST",
            "/registry/register",
            Some(a2a_agent_payload("MathAgent v2", agent_url)),
        ),
    )
    .await;
    assert_eq!(renewed.status, StatusCode::OK);
    let listed = send(
        &app.router,
        public_json_request("GET", "/registry/agents", None),
    )
    .await;
    let listed_json = listed.json();
    assert_eq!(listed_json.as_array().unwrap().len(), 1);
    assert_eq!(listed_json[0]["name"], "MathAgent v2");

    // Admin endpoints require the admin token and expose heartbeat state.
    let admin_unauthorized = send(
        &app.router,
        admin_request("GET", "/api/v1/a2a/agents", None, None),
    )
    .await;
    assert_eq!(admin_unauthorized.status, StatusCode::UNAUTHORIZED);
    let admin_list = send(
        &app.router,
        admin_request("GET", "/api/v1/a2a/agents", Some(ADMIN_TOKEN), None),
    )
    .await;
    assert_eq!(admin_list.status, StatusCode::OK, "{}", admin_list.text());
    let admin_json = admin_list.json();
    assert_eq!(admin_json["total"], 1);
    assert_eq!(admin_json["online"], 1);
    assert_eq!(admin_json["offline"], 0);
    assert_eq!(admin_json["items"][0]["online"], true);
    assert_eq!(admin_json["items"][0]["card"]["name"], "MathAgent v2");
    assert!(admin_json["items"][0]["registered_at"].is_string());
    assert!(admin_json["items"][0]["last_seen"].is_string());
    assert!(admin_json["items"][0]["expires_in_secs"].as_u64().unwrap() <= 45);

    let admin_detail = send(
        &app.router,
        admin_request(
            "GET",
            &format!("/api/v1/a2a/agents/{encoded_url}"),
            Some(ADMIN_TOKEN),
            None,
        ),
    )
    .await;
    assert_eq!(
        admin_detail.status,
        StatusCode::OK,
        "{}",
        admin_detail.text()
    );
    assert_eq!(admin_detail.json()["card"]["url"], agent_url);
    let admin_missing = send(
        &app.router,
        admin_request(
            "GET",
            "/api/v1/a2a/agents/http%3A%2F%2F127.0.0.1%3A9999",
            Some(ADMIN_TOKEN),
            None,
        ),
    )
    .await;
    assert_eq!(admin_missing.status, StatusCode::NOT_FOUND);
    assert_eq!(admin_missing.json()["error"]["code"], "not_found");

    let status = send(
        &app.router,
        admin_request("GET", "/api/v1/a2a/status", Some(ADMIN_TOKEN), None),
    )
    .await;
    assert_eq!(status.status, StatusCode::OK);
    let status_json = status.json();
    assert_eq!(status_json["name"], "Central Agent Registry");
    assert_eq!(status_json["max_age_secs"], 45);
    assert_eq!(status_json["prune_interval_secs"], 15);
    assert_eq!(status_json["total"], 1);
    assert_eq!(status_json["online"], 1);
    assert_eq!(
        status_json["registry_card"]["capabilities"]["agent_discovery"],
        true
    );
    assert_eq!(
        status_json["registry_card"]["capabilities"]["registry"],
        true
    );

    // Registry self-description endpoints used by A2A clients.
    for path in ["/.well-known/agent.json", "/a2a/agent.json", "/agent.json"] {
        let card = send(&app.router, public_json_request("GET", path, None)).await;
        assert_eq!(card.status, StatusCode::OK, "path {path}");
        assert_eq!(card.json()["name"], "Central Agent Registry");
        assert_eq!(card.json()["protocolVersion"], "0.3.0");
    }
    let health = send(&app.router, public_json_request("GET", "/a2a/health", None)).await;
    assert_eq!(health.json(), json!({ "status": "ok" }));
    let metadata = send(
        &app.router,
        public_json_request("GET", "/a2a/metadata", None),
    )
    .await;
    assert_eq!(metadata.json()["agent_type"], "A2aRegistry");
    assert_eq!(metadata.json()["capabilities"][0], "agent_discovery");

    // Unregister semantics mirror the reference registry.
    let unregister_missing = send(
        &app.router,
        public_json_request("POST", "/registry/unregister", Some(json!({}))),
    )
    .await;
    assert_eq!(unregister_missing.status, StatusCode::BAD_REQUEST);
    assert_eq!(unregister_missing.json()["success"], false);
    let unregister_unknown = send(
        &app.router,
        public_json_request(
            "POST",
            "/registry/unregister",
            Some(json!({ "url": "http://127.0.0.1:9999" })),
        ),
    )
    .await;
    assert_eq!(unregister_unknown.status, StatusCode::OK);
    assert_eq!(unregister_unknown.json(), json!({ "success": false }));
    let unregister = send(
        &app.router,
        public_json_request(
            "POST",
            "/registry/unregister",
            Some(json!({ "url": agent_url })),
        ),
    )
    .await;
    assert_eq!(unregister.status, StatusCode::OK);
    assert_eq!(unregister.json(), json!({ "success": true }));
    let after = send(
        &app.router,
        public_json_request("GET", "/registry/agents", None),
    )
    .await;
    assert_eq!(after.json(), json!([]));
    let heartbeat_after = send(
        &app.router,
        public_json_request(
            "POST",
            "/registry/heartbeat",
            Some(json!({ "url": agent_url })),
        ),
    )
    .await;
    assert_eq!(heartbeat_after.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a2a_registry_validates_prunes_and_allows_admin_removal() {
    let app = app().await;

    // Validation failures return the registry action envelope.
    let missing_url = send(
        &app.router,
        public_json_request("POST", "/registry/register", Some(json!({}))),
    )
    .await;
    assert_eq!(missing_url.status, StatusCode::BAD_REQUEST);
    assert_eq!(missing_url.json()["success"], false);
    assert_eq!(missing_url.json()["error"], "URL is required");

    let invalid_url = send(
        &app.router,
        public_json_request(
            "POST",
            "/registry/register",
            Some(json!({ "name": "Bad", "url": "ftp://example.com" })),
        ),
    )
    .await;
    assert_eq!(invalid_url.status, StatusCode::BAD_REQUEST);
    assert_eq!(invalid_url.json()["success"], false);

    let malformed = send(
        &app.router,
        Request::builder()
            .method("POST")
            .uri("/registry/register")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from("{not-json"))
            .expect("request"),
    )
    .await;
    assert_eq!(malformed.status, StatusCode::BAD_REQUEST);
    assert_eq!(malformed.json()["success"], false);
    assert_eq!(malformed.json()["error"], "Invalid JSON payload");

    let first_url = "http://127.0.0.1:5001";
    let second_url = "http://127.0.0.1:5002";
    for (name, url) in [("MathAgent", first_url), ("WeatherAgent", second_url)] {
        let response = send(
            &app.router,
            public_json_request(
                "POST",
                "/registry/register",
                Some(a2a_agent_payload(name, url)),
            ),
        )
        .await;
        assert_eq!(response.status, StatusCode::OK);
    }

    // TTL pruning removes agents whose last_seen is older than max_age.
    let future = chrono::Utc::now() + chrono::Duration::seconds(60);
    let survivors = app.state.prune_inactive_a2a_agents_at(future).await;
    assert_eq!(survivors, 2);
    let after_prune = send(
        &app.router,
        public_json_request("GET", "/registry/agents", None),
    )
    .await;
    assert_eq!(after_prune.json(), json!([]));

    // Admin delete removes an agent immediately; missing/unauthorized are errors.
    let register = send(
        &app.router,
        public_json_request(
            "POST",
            "/registry/register",
            Some(a2a_agent_payload("MathAgent", first_url)),
        ),
    )
    .await;
    assert_eq!(register.status, StatusCode::OK);

    let encoded_url = "http%3A%2F%2F127.0.0.1%3A5001";
    let delete_unauthorized = send(
        &app.router,
        admin_request(
            "DELETE",
            &format!("/api/v1/a2a/agents/{encoded_url}"),
            None,
            None,
        ),
    )
    .await;
    assert_eq!(delete_unauthorized.status, StatusCode::UNAUTHORIZED);
    let deleted = send(
        &app.router,
        admin_request(
            "DELETE",
            &format!("/api/v1/a2a/agents/{encoded_url}"),
            Some(ADMIN_TOKEN),
            None,
        ),
    )
    .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    let deleted_again = send(
        &app.router,
        admin_request(
            "DELETE",
            &format!("/api/v1/a2a/agents/{encoded_url}"),
            Some(ADMIN_TOKEN),
            None,
        ),
    )
    .await;
    assert_eq!(deleted_again.status, StatusCode::NOT_FOUND);
    let after_delete = send(
        &app.router,
        public_json_request("GET", "/registry/agents", None),
    )
    .await;
    assert_eq!(after_delete.json(), json!([]));
}

fn encode_path_segment(raw: &str) -> String {
    let mut encoded = String::new();
    for byte in raw.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(char::from(byte));
            }
            other => encoded.push_str(&format!("%{other:02X}")),
        }
    }
    encoded
}

#[tokio::test]
async fn a2a_invoke_agent_calls_registered_upstream_and_sanitizes_failures() {
    let app = app().await;

    // Register a python_a2a style agent backed by wiremock.
    let success_server = MockServer::start().await;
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
        .mount(&success_server)
        .await;
    let success_url = success_server.uri();
    let registered = send(
        &app.router,
        public_json_request(
            "POST",
            "/registry/register",
            Some(a2a_agent_payload("MathAgent", &success_url)),
        ),
    )
    .await;
    assert_eq!(registered.status, StatusCode::OK, "{}", registered.text());
    let invoke_path = format!("/api/v1/a2a/agents/{}", encode_path_segment(&success_url));

    // Admin auth, lookup and payload validation.
    let unauthorized = send(
        &app.router,
        admin_request(
            "POST",
            &invoke_path,
            None,
            Some(json!({ "message": "1 + 2 等于几" })),
        ),
    )
    .await;
    assert_eq!(unauthorized.status, StatusCode::UNAUTHORIZED);
    let missing = send(
        &app.router,
        admin_request(
            "POST",
            &format!(
                "/api/v1/a2a/agents/{}",
                encode_path_segment("http://127.0.0.1:1")
            ),
            Some(ADMIN_TOKEN),
            Some(json!({ "message": "hi" })),
        ),
    )
    .await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(missing.json()["error"]["code"], "not_found");
    let blank = send(
        &app.router,
        admin_request(
            "POST",
            &invoke_path,
            Some(ADMIN_TOKEN),
            Some(json!({ "message": "   " })),
        ),
    )
    .await;
    assert_eq!(blank.status, StatusCode::BAD_REQUEST);
    assert_eq!(blank.json()["error"]["code"], "invalid_request");
    let bad_timeout = send(
        &app.router,
        admin_request(
            "POST",
            &invoke_path,
            Some(ADMIN_TOKEN),
            Some(json!({ "message": "hi", "timeout_secs": 0 })),
        ),
    )
    .await;
    assert_eq!(bad_timeout.status, StatusCode::BAD_REQUEST);
    let malformed = send(
        &app.router,
        Request::builder()
            .method("POST")
            .uri(&invoke_path)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::AUTHORIZATION, format!("Bearer {ADMIN_TOKEN}"))
            .body(Body::from("{not-json"))
            .expect("request"),
    )
    .await;
    assert_eq!(malformed.status, StatusCode::BAD_REQUEST);
    assert_eq!(malformed.json()["error"]["code"], "invalid_request");

    // Successful test invocation extracts reply/state and returns raw result.
    let invoked = send(
        &app.router,
        admin_request(
            "POST",
            &invoke_path,
            Some(ADMIN_TOKEN),
            Some(json!({ "message": "1 + 2 等于几", "timeout_secs": 5 })),
        ),
    )
    .await;
    assert_eq!(invoked.status, StatusCode::OK, "{}", invoked.text());
    let invoked_json = invoked.json();
    assert_eq!(invoked_json["ok"], true);
    assert_eq!(invoked_json["reply"], "1 + 2 = 3");
    assert_eq!(invoked_json["state"], "completed");
    assert_eq!(invoked_json["result"]["id"], "task-1");
    assert_eq!(invoked_json["message"], "Agent 调用成功");
    assert!(invoked_json["latency_ms"].is_u64());

    // Google A2A fallback at the agent base URL is also reachable end-to-end.
    let google_server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/tasks/send"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&google_server)
        .await;
    Mock::given(method("POST"))
        .and(path("/a2a/tasks/send"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&google_server)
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
        .mount(&google_server)
        .await;
    let google_url = google_server.uri();
    let google_registered = send(
        &app.router,
        public_json_request(
            "POST",
            "/registry/register",
            Some(a2a_agent_payload("GoogleAgent", &google_url)),
        ),
    )
    .await;
    assert_eq!(google_registered.status, StatusCode::OK);
    let google_invoked = send(
        &app.router,
        admin_request(
            "POST",
            &format!("/api/v1/a2a/agents/{}", encode_path_segment(&google_url)),
            Some(ADMIN_TOKEN),
            Some(json!({ "message": "ping" })),
        ),
    )
    .await;
    assert_eq!(
        google_invoked.status,
        StatusCode::OK,
        "{}",
        google_invoked.text()
    );
    let google_json = google_invoked.json();
    assert_eq!(google_json["ok"], true);
    assert_eq!(google_json["reply"], "pong");
    assert_eq!(google_json["state"], Value::Null);
    assert_eq!(google_json["result"]["kind"], "message");

    // Upstream failures stay HTTP 200 with ok:false and sanitized message.
    let failing_server = MockServer::start().await;
    let leak_body = format!("{LEAK_MARKER} http://internal.invalid/secret");
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(500).set_body_string(leak_body))
        .mount(&failing_server)
        .await;
    let failing_url = failing_server.uri();
    let failing_registered = send(
        &app.router,
        public_json_request(
            "POST",
            "/registry/register",
            Some(a2a_agent_payload("FailingAgent", &failing_url)),
        ),
    )
    .await;
    assert_eq!(failing_registered.status, StatusCode::OK);
    let failed = send(
        &app.router,
        admin_request(
            "POST",
            &format!("/api/v1/a2a/agents/{}", encode_path_segment(&failing_url)),
            Some(ADMIN_TOKEN),
            Some(json!({ "message": "hello" })),
        ),
    )
    .await;
    assert_eq!(failed.status, StatusCode::OK, "{}", failed.text());
    let failed_text = failed.text();
    let failed_json = failed.json();
    assert_eq!(failed_json["ok"], false);
    assert_eq!(failed_json["reply"], Value::Null);
    assert_eq!(failed_json["result"], Value::Null);
    assert_eq!(failed_json["state"], Value::Null);
    assert_eq!(
        failed_json["message"],
        "调用失败：A2A Agent 返回错误，请检查 Agent 状态"
    );
    assert!(!failed_text.contains(LEAK_MARKER));
    assert!(!failed_text.contains(&failing_url));
}

#[tokio::test]
async fn a2a_invoke_rejects_private_agent_targets_without_private_upstream_opt_in() {
    let app = app_with_allow_private_upstreams(false).await;
    let private_url = "http://10.255.255.1:5001";
    let registered = send(
        &app.router,
        public_json_request(
            "POST",
            "/registry/register",
            Some(a2a_agent_payload("PrivateAgent", private_url)),
        ),
    )
    .await;
    assert_eq!(registered.status, StatusCode::OK, "{}", registered.text());

    let rejected = send(
        &app.router,
        admin_request(
            "POST",
            &format!("/api/v1/a2a/agents/{}", encode_path_segment(private_url)),
            Some(ADMIN_TOKEN),
            Some(json!({ "message": "hello" })),
        ),
    )
    .await;
    assert_eq!(
        rejected.status,
        StatusCode::BAD_REQUEST,
        "{}",
        rejected.text()
    );
    let rejected_json = rejected.json();
    assert_eq!(rejected_json["error"]["code"], "invalid_request");
    let message = rejected_json["error"]["message"]
        .as_str()
        .expect("error message");
    assert!(
        message.contains("SSRF"),
        "expected SSRF rejection, got: {message}"
    );
}
