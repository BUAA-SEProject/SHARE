//! SHARE API 服务启动入口（ADR06 / ADR08）。

use share_api::build_app;
use share_core::AppState;
use share_storage::{AppConfig, connect_pg_pool, ensure_initial_schema};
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
    let pool = connect_pg_pool(&config.database_url, 16).await?;
    ensure_initial_schema(&pool).await?;

    let app = build_app(AppState::new(pool, config));
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!(%addr, "share-api listening");
    axum::serve(listener, app).await?;
    Ok(())
}
