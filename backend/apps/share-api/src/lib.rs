//! SHARE API 服务装配库（00-foundation 冻结底座）。
//! 所有 8 个业务模块路由已预挂载至 `/api/v1`，并统一经过请求追踪与 `Cache-Control: no-store` 中间件。

use axum::{
    Json, Router,
    extract::State,
    middleware,
    routing::get,
};
use serde::Serialize;
use share_core::{AppError, AppState, request_id_and_no_store_middleware};
use share_storage::CapabilitiesSnapshot;

#[derive(Debug, Serialize)]
struct HealthResponse {
    status: &'static str,
    database: &'static str,
    capabilities: CapabilitiesSnapshot,
}

async fn health_handler(State(state): State<AppState>) -> Result<Json<HealthResponse>, AppError> {
    sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(&state.pool)
        .await
        .map_err(|err| {
            tracing::error!(error = %err, "database health check failed");
            AppError::Unavailable {
                code: "DATABASE_UNAVAILABLE",
                message: "authoritative database unreachable".to_string(),
                retryable: true,
            }
        })?;

    Ok(Json(HealthResponse {
        status: "ok",
        database: "ok",
        capabilities: state.config.capabilities(),
    }))
}

async fn capabilities_handler(State(state): State<AppState>) -> Json<CapabilitiesSnapshot> {
    Json(state.config.capabilities())
}

/// 构造完整 `/api/v1` Axum Router（供 `main.rs` 启动及集成测试复用）。
pub fn build_app(state: AppState) -> Router {
    let api_v1 = Router::new()
        .route("/health", get(health_handler))
        .route("/capabilities", get(capabilities_handler))
        .merge(share_mod_auth::router())
        .merge(share_mod_collection::router())
        .merge(share_mod_etl::router())
        .merge(share_mod_search::router())
        .merge(share_mod_claim::router())
        .merge(share_mod_governance::router())
        .merge(share_mod_stats::router())
        .merge(share_mod_ops::router());

    Router::new()
        .nest("/api/v1", api_v1)
        .layer(middleware::from_fn(request_id_and_no_store_middleware))
        .with_state(state)
}
