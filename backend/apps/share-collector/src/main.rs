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
        achievement_lineage: share_mod_etl::achievement_lineage_tx_writer(),
    };
    AppState::with_tx_services(pool, config, tx_services)
}

/// 独立执行调度与 ETL 两项 tick（互不因前项报错而跳过后项），返回 `(总处理数, 首个错误)`。
fn combine_pass_results<E>(
    sched: Result<usize, E>,
    etl: Result<usize, E>,
    mut on_err: impl FnMut(&'static str, &E),
) -> (usize, Option<E>) {
    let mut total = 0usize;
    let mut first_err = None;
    match sched {
        Ok(n) => total += n,
        Err(err) => {
            on_err("collection_scheduler", &err);
            first_err = Some(err);
        }
    }
    match etl {
        Ok(n) => total += n,
        Err(err) => {
            on_err("etl_batch_worker", &err);
            if first_err.is_none() {
                first_err = Some(err);
            }
        }
    }
    (total, first_err)
}

async fn run_pass(state: &AppState) -> (usize, Option<share_core::AppError>) {
    let sched = share_mod_collection::run_scheduler_tick(state).await;
    let etl = share_mod_etl::run_batch_worker_tick(state).await;
    combine_pass_results(sched, etl, |stage, err| {
        tracing::error!(stage, error = %err, "share-collector tick failed");
    })
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut sig) => {
                let _ = sig.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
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
    let run_ai_once = std::env::args().any(|arg| arg == "--ai-once");
    // 采集入库与 AI 治理使用独立数据库连接池，避免高并发治理（最高 48）与并行补录论文互相饿死连接。
    let etl_pool = connect_pg_pool(&config.database_url, 8).await?;
    ensure_initial_schema(&etl_pool).await?;
    let state = build_worker_state(etl_pool, config.clone());

    tracing::info!(
        collection_module = share_mod_collection::MODULE_ID,
        etl_module = share_mod_etl::MODULE_ID,
        run_single_pass,
        poll_ms,
        "share-collector worker started"
    );

    if run_ai_once {
        let ai_pool = connect_pg_pool(&config.database_url, 32).await?;
        let ai_state = build_worker_state(ai_pool, config);
        let total = share_mod_etl::run_ai_governance_worker_tick(&ai_state).await?;
        tracing::info!(processed_items = total, "自动治理单轮完成");
        return Ok(());
    }
    if run_single_pass {
        let (total, err) = run_pass(&state).await;
        if let Some(e) = err {
            return Err(e.into());
        }
        tracing::info!(processed_items = total, "share-collector --once completed");
        return Ok(());
    }

    let ai_pool = connect_pg_pool(&config.database_url, 32).await?;
    let cleanup_pool = ai_pool.clone();
    let enrich_enabled = !matches!(
        std::env::var("EXTERNAL_ENRICH_ENABLED")
            .unwrap_or_else(|_| "true".into())
            .trim()
            .to_ascii_lowercase()
            .as_str(),
        "false" | "0" | "no" | "off"
    );
    let enrich_interval = Duration::from_secs(
        std::env::var("EXTERNAL_ENRICH_INTERVAL_SECS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(300)
            .max(10),
    );
    let enrich_pool = if enrich_enabled {
        Some(connect_pg_pool(&config.database_url, 4).await?)
    } else {
        None
    };
    let ai_state = build_worker_state(ai_pool, config);
    let (stop, mut shutdown) = tokio::sync::watch::channel(false);
    let mut enrich_shutdown = shutdown.clone();
    let delay = Duration::from_millis(poll_ms);
    let mut ai = tokio::spawn(async move {
        while !*shutdown.borrow() {
            match share_mod_etl::run_ai_governance_worker_tick(&ai_state).await {
                Ok(0) => {}
                Ok(_) => continue,
                Err(err) => tracing::error!(error=%err,"自动治理轮询失败"),
            }
            tokio::select! {
                _=shutdown.changed()=>break,
                _=tokio::time::sleep(delay)=>{}
            }
        }
    });
    let enrich = enrich_pool.map(|pool| {
        tokio::spawn(async move {
            // 启动后错峰 10 秒，避免冷启动瞬间与采集/治理抢占外部连接
            tokio::select! {
                _ = enrich_shutdown.changed() => return,
                _ = tokio::time::sleep(Duration::from_secs(10)) => {}
            }
            while !*enrich_shutdown.borrow() {
                let next_wait = match share_mod_etl::run_external_name_enrichment_tick(&pool).await
                {
                    Ok(0) => enrich_interval,
                    Ok(_) => Duration::from_secs(15),
                    Err(err) => {
                        tracing::warn!(error = %err, "外部三源姓名自动增量富化轮询失败");
                        enrich_interval
                    }
                };
                tokio::select! {
                    _ = enrich_shutdown.changed() => break,
                    _ = tokio::time::sleep(next_wait) => {}
                }
            }
        })
    });
    let signal = shutdown_signal();
    tokio::pin!(signal);
    loop {
        let pass = run_pass(&state);
        tokio::pin!(pass);
        let (work_done, _) = tokio::select! {
            _=&mut signal=>{pass.await;break;},
            result=&mut pass=>result,
        };
        if work_done == 0 {
            tokio::select! {
                _=&mut signal=>break,
                _=tokio::time::sleep(delay)=>{}
            }
        }
    }
    // 收到 SIGTERM / SIGINT 后立即停止继续领桶，短暂等待在途落库收尾后主动归还本进程持有的全部租约，
    // 避免 systemctl restart 后新进程干等旧租约过期。
    share_mod_etl::request_ai_governance_shutdown();
    let _ = stop.send(true);
    if tokio::time::timeout(Duration::from_secs(3), &mut ai)
        .await
        .is_err()
    {
        ai.abort();
        let _ = ai.await;
    }
    if let Some(mut handle) = enrich
        && tokio::time::timeout(Duration::from_secs(5), &mut handle)
            .await
            .is_err()
    {
        handle.abort();
        let _ = handle.await;
    }
    match share_mod_etl::release_owned_ai_governance_leases(&cleanup_pool).await {
        Ok(released) => tracing::info!(released, "停机已主动释放本进程持有的 AI 治理脏桶租约"),
        Err(err) => tracing::warn!(error = %err, "停机释放 AI 治理脏桶租约失败"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pass_runs_subsequent_ticks_and_propagates_first_error_for_once_mode() {
        let mut logged = Vec::new();
        let (total, err) = combine_pass_results::<&str>(Err("sched_boom"), Ok(4), |stage, _| {
            logged.push(stage);
        });
        assert_eq!(total, 4, "etl tick must still run when scheduler fails");
        assert_eq!(
            err,
            Some("sched_boom"),
            "--once mode must propagate failure"
        );
        assert_eq!(logged, vec!["collection_scheduler"]);
    }
}
