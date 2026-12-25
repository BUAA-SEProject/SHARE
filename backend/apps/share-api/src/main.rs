//! SHARE API 服务启动入口（ADR06 / ADR08）。

use share_api::{build_app, build_app_state};
use share_storage::{AppConfig, connect_pg_pool_with_timeout, ensure_initial_schema};
use std::net::SocketAddr;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env().add_directive("info".parse()?))
        .json()
        .init();

    let config = AppConfig::from_env()?;
    let addr: SocketAddr = format!("{}:{}", config.api_host, config.api_port).parse()?;
    let max_connections = std::env::var("DB_MAX_CONNECTIONS")
        .ok()
        .and_then(|value| value.trim().parse::<i64>().ok())
        .unwrap_or(32)
        .clamp(4, 128) as u32;
    let statement_timeout_ms = std::env::var("DB_STATEMENT_TIMEOUT_MS")
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .unwrap_or(30_000);
    let pool =
        connect_pg_pool_with_timeout(&config.database_url, max_connections, Some(statement_timeout_ms))
            .await?;
    ensure_initial_schema(&pool).await?;

    let app = build_app(build_app_state(pool, config));
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!(%addr, "share-api listening");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await?;
    Ok(())
}
