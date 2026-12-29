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

    let warmup_pool = pool.clone();
    let app = build_app(build_app_state(pool, config));
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!(%addr, "share-api listening");
    // 异步预热首页、默认团队星图、合作概览与管理台总览缓存，消除重启后首个用户的冷构建毛刺。
    let warmup_app = app.clone();
    tokio::spawn(async move {
        use tower::ServiceExt;
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        for path in [
            "/api/v1/public/home-overview",
            "/api/v1/collaboration/teams",
            "/api/v1/collaboration/overview",
        ] {
            if let Ok(req) = axum::http::Request::builder()
                .method("GET")
                .uri(path)
                .body(axum::body::Body::empty())
            {
                let started = std::time::Instant::now();
                match warmup_app.clone().oneshot(req).await {
                    Ok(resp) => tracing::info!(
                        path,
                        status = resp.status().as_u16(),
                        latency_ms = started.elapsed().as_millis() as u64,
                        "startup_cache_warmup_completed"
                    ),
                    Err(err) => tracing::warn!(path, error = %err, "startup_cache_warmup_failed"),
                }
            }
        }
        let started = std::time::Instant::now();
        match share_mod_ops::warmup_overview_cache(&warmup_pool).await {
            Ok(()) => tracing::info!(
                path = "/api/v1/admin/overview",
                latency_ms = started.elapsed().as_millis() as u64,
                "startup_cache_warmup_completed"
            ),
            Err(err) => tracing::warn!(
                path = "/api/v1/admin/overview",
                error = %err,
                "startup_cache_warmup_failed"
            ),
        }
        let started = std::time::Instant::now();
        match share_mod_etl::warmup_ai_governance_cache(&warmup_pool).await {
            Ok(()) => tracing::info!(
                path = "/api/v1/admin/ai/governance/overview",
                latency_ms = started.elapsed().as_millis() as u64,
                "startup_cache_warmup_completed"
            ),
            Err(err) => tracing::warn!(
                path = "/api/v1/admin/ai/governance/overview",
                error = %err,
                "startup_cache_warmup_failed"
            ),
        }
    });
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await?;
    Ok(())
}
