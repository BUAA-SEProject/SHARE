//! SHARE 采集与 ETL 后台工作进程入口（ADR02 / ADR06）。
//! 已预装配完整 `TxServices` 并轮询调用 `share_mod_collection::run_scheduler_tick` 与
//! `share_mod_etl::run_batch_worker_tick`。传入 `--once` 可执行单轮 tick 后退出（便于集成测试）。

use share_core::{AppState, tx_handoffs::TxServices};
use share_storage::{AppConfig, connect_pg_pool, ensure_initial_schema};
use std::time::Duration;
use tracing_subscriber::EnvFilter;

fn build_worker_state(pool: sqlx::PgPool, config: AppConfig) -> AppState {
    let tx_services = TxServices {
        collection_task: share_mod_collection::collection_task_tx_writer(),
        manual_source: share_mod_collection::manual_source_tx_writer(),
        review_case: share_mod_governance::review_case_tx_writer(),
        binding: share_mod_claim::binding_tx_writer(),
        notification: share_mod_ops::notification_tx_writer(),
        classification: share_mod_etl::classification_tx_writer(),
    };
    AppState::with_tx_services(pool, config, tx_services)
}

async fn run_once(state: &AppState) -> usize {
    let scheduled = match share_mod_collection::run_scheduler_tick(state).await {
        Ok(n) => n,
        Err(err) => {
            tracing::error!(error = %err, "collection scheduler tick failed");
            0
        }
    };
    let processed = match share_mod_etl::run_batch_worker_tick(state).await {
        Ok(n) => n,
        Err(err) => {
            tracing::error!(error = %err, "etl batch worker tick failed");
            0
        }
    };
    scheduled + processed
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env().add_directive("info".parse()?))
        .json()
        .init();

    let run_single_pass = std::env::args().any(|arg| arg == "--once");
    let poll_ms = std::env::var("WORKER_POLL_MS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(1000)
        .max(50);

    let config = AppConfig::from_env()?;
    let pool = connect_pg_pool(&config.database_url, 8).await?;
    ensure_initial_schema(&pool).await?;
    let state = build_worker_state(pool, config);

    tracing::info!(
        collection_module = share_mod_collection::MODULE_ID,
        etl_module = share_mod_etl::MODULE_ID,
        run_single_pass,
        poll_ms,
        "share-collector worker started"
    );

    if run_single_pass {
        let total = run_once(&state).await;
        tracing::info!(processed_items = total, "share-collector --once completed");
        return Ok(());
    }

    loop {
        let work_done = run_once(&state).await;
        if work_done > 0 {
            continue;
        }
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                tracing::info!("share-collector received shutdown signal");
                break;
            }
            _ = tokio::time::sleep(Duration::from_millis(poll_ms)) => {}
        }
    }
    Ok(())
}
