//! Executable entry point for the AI gateway.

mod config;

use std::path::Path;

use anyhow::{Context, Result};
use gateway_proxy::state::AppState;
use gateway_proxy::{build_router, openapi};
use gateway_storage::DatabaseStore;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<()> {
    init_tracing();
    let args: Vec<String> = std::env::args().collect();
    if let Some(position) = args.iter().position(|arg| arg == "--dump-openapi") {
        let target = args
            .get(position + 1)
            .filter(|value| !value.starts_with("--"))
            .map(String::as_str)
            .unwrap_or("docs/openapi.json");
        write_openapi(target)?;
        return Ok(());
    }

    let settings = config::load_settings()?;
    let store = DatabaseStore::connect(&settings.database_url)
        .await
        .context("连接数据库失败")?;
    store.migrate().await.context("执行数据库迁移失败")?;
    tracing::info!(
        database = store.kind().as_str(),
        "database connected and migrated"
    );
    let state = AppState::new(settings.clone(), store)
        .await
        .context("初始化网关状态失败")?;

    if !settings.admin_auth_enabled() {
        tracing::warn!(
            "GATEWAY_ADMIN_TOKEN 未设置：管理 API 当前无需认证，仅建议在本地开发环境使用"
        );
    }
    if settings.allow_private_upstreams {
        tracing::warn!(
            "GATEWAY_ALLOW_PRIVATE_UPSTREAMS=true：已关闭上游 Base URL 的 SSRF 私网防护"
        );
    }

    let listener = tokio::net::TcpListener::bind((settings.host.as_str(), settings.port))
        .await
        .with_context(|| format!("无法监听 {}:{}", settings.host, settings.port))?;
    let local_addr = listener.local_addr().context("无法获取监听地址")?;
    tracing::info!(address = %local_addr, "AI Gateway listening");

    let app = build_router(state);
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .context("HTTP 服务异常退出")?;
    Ok(())
}

fn write_openapi(target: &str) -> Result<()> {
    let path = Path::new(target);
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("无法创建目录 {}", parent.display()))?;
    }
    let mut document = openapi::openapi_json();
    document.push('\n');
    std::fs::write(path, document).with_context(|| format!("无法写入 {}", path.display()))?;
    println!("OpenAPI document written to {}", path.display());
    Ok(())
}

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,gateway_proxy=debug,gateway_providers=debug"));
    let json_logs = std::env::var("GATEWAY_LOG_FORMAT")
        .map(|value| value.eq_ignore_ascii_case("json"))
        .unwrap_or(false);
    if json_logs {
        let _ = tracing_subscriber::fmt()
            .json()
            .with_env_filter(filter)
            .try_init();
    } else {
        let _ = tracing_subscriber::fmt()
            .compact()
            .with_env_filter(filter)
            .try_init();
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut signal) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            signal.recv().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    tracing::info!("shutdown signal received, stopping server");
}
