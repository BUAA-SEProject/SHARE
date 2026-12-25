//! SHARE Outbox 投影与通知后台工作进程入口（ADR03 / ADR06）。
//! 已预装配完整 `TxServices` 并轮询调用 `share_mod_search::run_projector_tick`、
//! `share_mod_stats::run_projector_tick` 与 `share_mod_ops::run_notifier_tick`。
//! 传入 `--once` 可执行单轮 tick 后退出（便于集成测试）。

use share_core::{AppState, tx_handoffs::TxServices};
use share_storage::{AppConfig, connect_pg_pool, ensure_initial_schema, run_housekeeping_tick};
use std::time::Duration;
use tokio::sync::watch;
use tracing_subscriber::EnvFilter;

fn build_worker_state(pool: sqlx::PgPool, config: AppConfig) -> AppState {
    let tx_services = TxServices {
        collection_task: share_mod_collection::collection_task_tx_writer(),
        manual_source: share_mod_collection::manual_source_tx_writer(),
        review_case: share_mod_governance::review_case_tx_writer(),
        binding: share_mod_claim::binding_tx_writer(),
        notification: share_mod_ops::notification_tx_writer(),
        classification: share_mod_etl::classification_tx_writer(),
        achievement_lineage: share_mod_etl::achievement_lineage_tx_writer(),
    };
    AppState::with_tx_services(pool, config, tx_services)
}

/// 独立执行检索、统计、认领维护与通知四项投影 tick（互不因前项失败而跳过后项），返回 `(总处理数, 首个错误)`。
fn combine_pass_results<E>(
    search: Result<usize, E>,
    stats: Result<usize, E>,
    claim_maintenance: Result<usize, E>,
    notify: Result<usize, E>,
    mut on_err: impl FnMut(&'static str, &E),
) -> (usize, Option<E>) {
    let mut total = 0usize;
    let mut first_err = None;
    for (stage, res) in [
        ("search_projector", search),
        ("stats_projector", stats),
        ("claim_maintenance", claim_maintenance),
        ("notifier", notify),
    ] {
        match res {
            Ok(n) => total += n,
            Err(err) => {
                on_err(stage, &err);
                if first_err.is_none() {
                    first_err = Some(err);
                }
            }
        }
    }
    (total, first_err)
}

async fn run_pass(state: &AppState) -> (usize, Option<share_core::AppError>) {
    let search = share_mod_search::run_projector_tick(state).await;
    let stats = share_mod_stats::run_projector_tick(state).await;
    let claim_maintenance = share_mod_claim::run_claim_maintenance_tick(state).await;
    let notify = share_mod_ops::run_notifier_tick(state).await;
    combine_pass_results(search, stats, claim_maintenance, notify, |stage, err| {
        tracing::error!(stage, error = %err, "share-projector tick failed");
    })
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
    let pool = connect_pg_pool(&config.database_url, 16).await?;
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
        let (total, err) = run_pass(&state).await;
        if let Some(e) = err {
            return Err(e.into());
        }
        tracing::info!(processed_items = total, "share-projector --once completed");
        return Ok(());
    }

    let coalesce = Duration::from_millis(
        std::env::var("STATS_COALESCE_MS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(30_000),
    );
    let (shutdown, stop) = watch::channel(false);
    let poll = Duration::from_millis(poll_ms);
    let workers = [
        tokio::spawn(team_atlas_worker(state.clone(), stop.clone())),
        tokio::spawn(housekeeping_worker(state.pool.clone(), stop.clone())),
        tokio::spawn(worker(
            state.clone(),
            stop.clone(),
            poll,
            Duration::ZERO,
            "search_projector",
            share_mod_search::run_projector_tick,
        )),
        tokio::spawn(worker(
            state.clone(),
            stop.clone(),
            poll,
            coalesce,
            "stats_projector",
            share_mod_stats::run_projector_tick,
        )),
        tokio::spawn(worker(
            state.clone(),
            stop.clone(),
            Duration::from_secs(30),
            Duration::ZERO,
            "claim_maintenance",
            share_mod_claim::run_claim_maintenance_tick,
        )),
        tokio::spawn(worker(
            state,
            stop,
            poll,
            Duration::ZERO,
            "notifier",
            share_mod_ops::run_notifier_tick,
        )),
    ];
    tokio::signal::ctrl_c().await?;
    shutdown.send_replace(true);
    // 让已领取的任务完成投递与回执，再关闭连接池。
    let mut failure = None;
    for task in workers {
        if let Err(err) = task.await {
            failure = Some(err);
        }
    }
    if let Some(err) = failure {
        return Err(err.into());
    }
    Ok(())
}

async fn team_atlas_worker(state: AppState, mut stop: watch::Receiver<bool>) {
    let interval = std::env::var("TEAM_ATLAS_INTERVAL_SECS")
        .ok()
        .and_then(|value| value.parse().ok())
        .filter(|&secs| secs > 0)
        .unwrap_or(900);
    let mut delay = Duration::from_secs(2);
    while !*stop.borrow() {
        tokio::select! {
            _ = stop.changed() => return,
            _ = tokio::time::sleep(delay) => {}
        }
        tokio::select! {
            _ = stop.changed() => return,
            result = share_mod_stats::refresh_team_atlases(&state) => {
                if let Err(err) = result {
                    tracing::error!(error = %err, "团队星图刷新失败");
                }
            }
        }
        delay = Duration::from_secs(interval);
    }
}

async fn housekeeping_worker(pool: sqlx::PgPool, mut stop: watch::Receiver<bool>) {
    let interval = std::env::var("HOUSEKEEPING_INTERVAL_SECS")
        .ok()
        .and_then(|value| value.parse().ok())
        .filter(|&secs| secs > 0)
        .unwrap_or(900);
    let mut delay = Duration::from_secs(60);
    while !*stop.borrow() {
        tokio::select! {
            _ = stop.changed() => return,
            _ = tokio::time::sleep(delay) => {}
        }
        tokio::select! {
            _ = stop.changed() => return,
            result = run_housekeeping_tick(&pool) => {
                match result {
                    Ok(removed) if removed > 0 => {
                        tracing::info!(removed, "housekeeping pruned expired rows");
                    }
                    Ok(_) => {}
                    Err(err) => tracing::error!(error = %err, "housekeeping tick failed"),
                }
            }
        }
        delay = Duration::from_secs(interval);
    }
}

fn should_wait(remaining: Duration, urgent: Result<bool, share_core::AppError>) -> bool {
    !remaining.is_zero() && matches!(urgent, Ok(false))
}

async fn worker(
    state: AppState,
    mut stop: watch::Receiver<bool>,
    poll: Duration,
    coalesce: Duration,
    stage: &'static str,
    tick: impl AsyncFn(&AppState) -> Result<usize, share_core::AppError>,
) {
    while !*stop.borrow() {
        match tick(&state).await {
            Ok(n) if n > 0 => {
                // 等待期间按轮询周期检查新到的下架事件，避免大窗口延迟下架。
                let start = tokio::time::Instant::now();
                while start.elapsed() < coalesce {
                    let urgent = share_mod_stats::has_urgent_takedown_pending(&state.pool).await;
                    let remaining = coalesce.saturating_sub(start.elapsed());
                    if !should_wait(remaining, urgent) {
                        break;
                    }
                    tokio::select! {
                        _ = stop.changed() => return,
                        _ = tokio::time::sleep(remaining.min(poll).min(Duration::from_secs(1))) => {}
                    }
                }
                continue;
            }
            Ok(_) => {}
            Err(err) => tracing::error!(stage, error = %err, "后台任务执行失败"),
        }
        tokio::select! {
            _ = stop.changed() => break,
            _ = tokio::time::sleep(poll) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_normal_stats_updates_wait() {
        let window = Duration::from_secs(5);
        assert!(should_wait(window, Ok(false)));
        assert!(!should_wait(Duration::ZERO, Ok(false)));
        assert!(!should_wait(window, Ok(true)));
        assert!(!should_wait(
            window,
            Err(share_core::AppError::Internal("查询失败".into()))
        ));
    }

    #[test]
    fn pass_isolates_failures_and_propagates_first_error_for_once_mode() {
        let mut logged = Vec::new();
        let (total, err) =
            combine_pass_results::<&str>(Err("search_down"), Ok(3), Ok(1), Ok(2), |stage, _| {
                logged.push(stage);
            });
        assert_eq!(
            total, 6,
            "stats, claim maintenance and notifier must still run when search fails"
        );
        assert_eq!(
            err,
            Some("search_down"),
            "--once mode must propagate failure"
        );
        assert_eq!(logged, vec!["search_projector"]);
    }
}
