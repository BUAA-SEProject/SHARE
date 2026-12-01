//! SHARE Outbox 投影与通知后台工作进程入口（ADR03 / ADR06）。
//! 已预装配完整 `TxServices` 并轮询调用 `share_mod_search::run_projector_tick`、
//! `share_mod_stats::run_projector_tick` 与 `share_mod_ops::run_notifier_tick`。
//! 传入 `--once` 可执行单轮 tick 后退出（便于集成测试）。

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
    let search_done = match share_mod_search::run_projector_tick(state).await {
        Ok(n) => n,
        Err(err) => {
            tracing::error!(error = %err, "search_projector tick failed");
            0
        }
    };
    let stats_done = match share_mod_stats::run_projector_tick(state).await {
        Ok(n) => n,
        Err(err) => {
            tracing::error!(error = %err, "stats_projector tick failed");
            0
        }
    };
    let notify_done = match share_mod_ops::run_notifier_tick(state).await {
        Ok(n) => n,
        Err(err) => {
            tracing::error!(error = %err, "notifier tick failed");
            0
        }
    };
    search_done + stats_done + notify_done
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
    let opensearch_url = config.opensearch_url.clone();
    let state = build_worker_state(pool, config);

    tracing::info!(
        search_module = share_mod_search::MODULE_ID,
        stats_module = share_mod_stats::MODULE_ID,
        ops_module = share_mod_ops::MODULE_ID,
        opensearch_url = %opensearch_url,
        run_single_pass,
        poll_ms,
        "share-projector worker started"
    );

    if run_single_pass {
        let total = run_once(&state).await;
        tracing::info!(processed_items = total, "share-projector --once completed");
        return Ok(());
    }

    loop {
        let work_done = run_once(&state).await;
        if work_done > 0 {
            continue;
        }
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                tracing::info!("share-projector received shutdown signal");
                break;
            }
            _ = tokio::time::sleep(Duration::from_millis(poll_ms)) => {}
        }
    }
    Ok(())
}
