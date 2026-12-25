//! SHARE API 服务装配库（00-foundation 冻结底座）。
//! 所有 8 个业务模块路由与 7 个跨模块同事务写入器均在此一次性装配，
//! 统一经过请求追踪（错误头体一致）与 `Cache-Control: no-store` 中间件。

use axum::{
    Json, Router,
    extract::{Request, State},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Serialize;
use share_core::{
    AppError, AppState, request_id_and_no_store_middleware,
    tx_handoffs::TxServices,
};
use share_storage::{AppConfig, CapabilitiesSnapshot};
use sqlx::PgPool;
use std::{sync::Arc, time::Duration};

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

/// 一次性装配 7 个跨模块同事务写入器（业务 crate 间零循环依赖）。
pub fn assemble_tx_services() -> TxServices {
    TxServices {
        collection_task: share_mod_collection::collection_task_tx_writer(),
        manual_source: share_mod_collection::manual_source_tx_writer(),
        review_case: share_mod_governance::review_case_tx_writer(),
        binding: share_mod_claim::binding_tx_writer(),
        notification: share_mod_ops::notification_tx_writer(),
        classification: share_mod_etl::classification_tx_writer(),
        achievement_lineage: share_mod_etl::achievement_lineage_tx_writer(),
    }
}

/// 构造包含完整跨模块 `TxServices` 的共享 `AppState`。
pub fn build_app_state(pool: PgPool, config: AppConfig) -> AppState {
    AppState::with_tx_services(pool, config, assemble_tx_services())
}

async fn request_timeout_middleware(req: Request, next: Next) -> Response {
    let secs = std::env::var("API_REQUEST_TIMEOUT_SECS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|&v| v > 0)
        .unwrap_or(60);
    match tokio::time::timeout(Duration::from_secs(secs), next.run(req)).await {
        Ok(resp) => resp,
        Err(_) => AppError::Unavailable {
            code: "REQUEST_TIMEOUT",
            message: "request timed out".to_string(),
            retryable: true,
        }
        .into_response(),
    }
}

/// 构造完整 `/api/v1` Axum Router（供 `main.rs` 启动及集成测试复用）。
/// 注意：`GET /api/v1/capabilities` 由 `share_mod_auth::router()` 唯一注册，宿主不重复挂载。
pub fn build_app(state: AppState) -> Router {
    let config = state.config.clone();
    let mailer: Arc<dyn share_mod_governance::VerifiedContactMailer> =
        Arc::new(move |request, contact: String, token: String| {
            let config = config.clone();
            async move {
                // 异步投递撤回码邮件，避免 15s SMTP 阻塞 API 工作线程或拖垮连接池。
                tokio::spawn(async move {
                    if let Err(code) =
                        share_mod_ops::send_withdraw_token(&config, request, &contact, &token).await
                    {
                        tracing::warn!(code, "隐私异议撤回邮件投递失败");
                    }
                });
            }
        });
    let search = share_mod_search::SearchServices::from_app_state(&state);
    let api_v1 = Router::new()
        .route("/health", get(health_handler))
        .merge(share_mod_auth::router())
        .merge(share_mod_collection::router())
        .merge(share_mod_etl::router())
        .merge(share_mod_search::router_with_services(search))
        .merge(share_mod_claim::router())
        .merge(share_mod_governance::router().layer(axum::Extension(mailer)))
        .merge(share_mod_stats::router())
        .merge(share_mod_ops::router());

    Router::new()
        .nest("/api/v1", api_v1)
        .layer(middleware::from_fn(request_timeout_middleware))
        .layer(middleware::from_fn(request_id_and_no_store_middleware))
        .with_state(state)
}
