//! HTTP layer for the AI gateway: admin CRUD, OpenAI-compatible data plane,
//! auth middleware, CORS and OpenAPI generation.

#![warn(missing_docs)]

pub mod auth;
pub mod dto;
pub mod error;
pub mod handlers;
pub mod openapi;
pub mod state;

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::http::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE};
use axum::http::{HeaderName, HeaderValue, Method};
use axum::middleware;
use axum::routing::{get, post};
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer};
use tower_http::trace::TraceLayer;

use crate::handlers::{a2a, applications, gateway, health, mcp, organizations, providers, users};
use crate::state::AppState;

/// Request/response correlation header.
pub const REQUEST_ID_HEADER: &str = "x-request-id";

/// Build the complete Axum application.
pub fn build_router(state: Arc<AppState>) -> Router {
    let admin_routes = Router::new()
        .route(
            "/providers",
            get(providers::list_providers).post(providers::create_provider),
        )
        .route(
            "/providers/{id}",
            get(providers::get_provider)
                .put(providers::update_provider)
                .delete(providers::delete_provider),
        )
        .route("/providers/test", post(providers::test_provider_draft))
        .route("/providers/{id}/test", post(providers::test_provider))
        .route(
            "/organizations",
            get(organizations::list_organizations).post(organizations::create_organization),
        )
        .route(
            "/organizations/{id}",
            get(organizations::get_organization)
                .put(organizations::update_organization)
                .delete(organizations::delete_organization),
        )
        .route("/users", get(users::list_users).post(users::create_user))
        .route(
            "/users/{id}",
            get(users::get_user)
                .put(users::update_user)
                .delete(users::delete_user),
        )
        .route(
            "/applications",
            get(applications::list_applications).post(applications::create_application),
        )
        .route(
            "/applications/{id}",
            get(applications::get_application)
                .put(applications::update_application)
                .delete(applications::delete_application),
        )
        .route(
            "/mcp/servers",
            get(mcp::list_mcp_servers).post(mcp::create_mcp_server),
        )
        .route(
            "/mcp/servers/{id}",
            get(mcp::get_mcp_server)
                .put(mcp::update_mcp_server)
                .delete(mcp::delete_mcp_server),
        )
        .route(
            "/mcp/servers/{id}/refresh",
            post(mcp::refresh_mcp_server_tools),
        )
        .route("/mcp/servers/{id}/test", post(mcp::test_mcp_server))
        .route(
            "/mcp/servers/{id}/tools/call",
            post(mcp::call_mcp_server_tool),
        )
        .route("/mcp/test", post(mcp::test_mcp_server_draft))
        .route("/mcp/tools", get(mcp::list_mcp_tools))
        .route("/a2a/agents", get(a2a::list_a2a_agents))
        .route(
            "/a2a/agents/{*url}",
            get(a2a::get_a2a_agent)
                .post(a2a::invoke_a2a_agent)
                .delete(a2a::delete_a2a_agent),
        )
        .route("/a2a/status", get(a2a::a2a_registry_status));
    let admin_routes = admin_routes.route_layer(middleware::from_fn_with_state(
        state.clone(),
        auth::require_admin,
    ));

    let gateway_routes = Router::new()
        .route("/models", get(gateway::list_models))
        .route("/chat/completions", post(gateway::chat_completions))
        .route("/mcp", post(mcp::mcp_rpc))
        .route("/mcp/servers", get(mcp::list_public_mcp_servers))
        .route("/mcp/tools", get(mcp::list_public_mcp_tools))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            auth::require_gateway,
        ));

    let request_id_header = HeaderName::from_static(REQUEST_ID_HEADER);
    let router = Router::new()
        .nest("/api/v1", admin_routes)
        .nest("/v1", gateway_routes)
        .route("/registry/register", post(a2a::register_agent))
        .route("/registry/heartbeat", post(a2a::heartbeat_agent))
        .route("/registry/unregister", post(a2a::unregister_agent))
        .route("/registry/agents", get(a2a::list_registry_agents))
        .route("/registry/agents/{*url}", get(a2a::get_registry_agent))
        .route("/a2a/agents", get(a2a::list_a2a_agents_compat))
        .route("/a2a/health", get(a2a::a2a_health))
        .route("/a2a/metadata", get(a2a::a2a_metadata))
        .route("/.well-known/agent.json", get(a2a::registry_agent_card))
        .route("/a2a/agent.json", get(a2a::registry_agent_card))
        .route("/agent.json", get(a2a::registry_agent_card))
        .route("/healthz", get(health::health))
        .route("/api-docs/openapi.json", get(health::openapi_json));
    let router = router
        .layer(DefaultBodyLimit::max(state.settings.max_body_bytes))
        .layer(TraceLayer::new_for_http())
        .layer(PropagateRequestIdLayer::new(request_id_header.clone()))
        .layer(SetRequestIdLayer::new(request_id_header, MakeRequestUuid));

    let router = match cors_layer(&state.settings.cors_origins) {
        Some(cors) => router.layer(cors),
        None => router,
    };
    router.with_state(state)
}

fn cors_layer(origins: &[String]) -> Option<CorsLayer> {
    if origins.is_empty() {
        return None;
    }
    let origins: Vec<&str> = origins
        .iter()
        .map(String::as_str)
        .map(str::trim)
        .filter(|origin| !origin.is_empty())
        .collect();
    if origins.is_empty() {
        return None;
    }
    let allow_origin = if origins.contains(&"*") {
        AllowOrigin::any()
    } else {
        let values: Vec<HeaderValue> = origins
            .iter()
            .filter_map(|origin| HeaderValue::from_str(origin).ok())
            .collect();
        AllowOrigin::list(values)
    };
    Some(
        CorsLayer::new()
            .allow_origin(allow_origin)
            .allow_methods([
                Method::GET,
                Method::POST,
                Method::PUT,
                Method::DELETE,
                Method::OPTIONS,
            ])
            .allow_headers([AUTHORIZATION, CONTENT_TYPE, ACCEPT])
            .expose_headers([HeaderName::from_static(REQUEST_ID_HEADER)])
            .max_age(Duration::from_secs(3600)),
    )
}
