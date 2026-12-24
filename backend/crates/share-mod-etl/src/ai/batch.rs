//! 命令行与后台进程共同消费持久化任务。
use super::{runs, worker::run_ai_governance_worker_tick};
use crate::scholar_tx::{Result, db, invalid};
use share_core::{AppError, AppState};
use share_storage::{AppConfig, connect_pg_pool};
use std::time::Duration;
use uuid::Uuid;

pub async fn run(mut args: impl Iterator<Item = String>) -> Result<()> {
    let mut input = runs::Create::default();
    let mut org = None;
    while let Some(flag) = args.next() {
        let mut value = || {
            args.next()
                .filter(|s| !s.starts_with("--"))
                .ok_or_else(|| invalid("选项缺少参数"))
        };
        match flag.as_str() {
            "--help" | "-h" => {
                println!(
                    "默认预演全部活跃机构。用法 batch-disambiguate [--org 名称或UUID] [--max-items 数量] [--min-confidence 0.90] [--apply]"
                );
                return Ok(());
            }
            "--org" => org = Some(value()?),
            "--max-items" => {
                input.max_items = Some(value()?.parse().map_err(|_| invalid("数量无效"))?)
            }
            "--min-confidence" => {
                input.min_confidence = Some(value()?.parse().map_err(|_| invalid("置信度无效"))?)
            }
            "--apply" => input.mode = Some("apply".into()),
            _ => return Err(invalid("未知选项，请使用 --help 查看用法")),
        }
    }
    let config = AppConfig::from_env()?;
    let pool = connect_pg_pool(&config.database_url, 8).await?;
    if let Some(name) = org {
        let matches:Vec<Uuid>=sqlx::query_scalar("SELECT public_id FROM organizations WHERE status='active' AND (canonical_name=$1 OR public_id=$2)")
            .bind(name.trim()).bind(Uuid::parse_str(name.trim()).ok()).fetch_all(&pool).await.map_err(db)?;
        let [id] = matches.as_slice() else {
            return Err(invalid("请指定唯一的活跃机构"));
        };
        input.organization_id = Some(*id);
    }
    let state = AppState::new(pool, config);
    let summary = runs::create(&state.pool, input, None).await?;
    let id = serde_json::from_value(summary["id"].clone()).map_err(|_| invalid("任务编号无效"))?;
    loop {
        let work = run_ai_governance_worker_tick(&state).await?;
        let summary = {
            let mut conn = state.pool.acquire().await.map_err(db)?;
            runs::detail(&mut conn, id).await?
        };
        if !matches!(summary["status"].as_str(), Some("queued" | "running")) {
            println!(
                "任务 {id}  状态 {}  已处理 {}/{}  关联署名 {}  合并学者 {}  结案 {}  排除 {}  转人工 {}  失败 {}",
                summary["status"].as_str().unwrap_or_default(),
                summary["processed_total"],
                summary["discovered_total"],
                summary["linked_contributions"],
                summary["merged_scholars"],
                summary["resolved_review_cases"],
                summary["dismissed_total"],
                summary["manual_remaining"],
                summary["failed_total"]
            );
            if let Some(message) = summary["error_message"].as_str() {
                eprintln!("{message}");
            }
            return if summary["status"] == "completed" {
                Ok(())
            } else {
                Err(AppError::Internal("任务取消或包含失败项".into()))
            };
        }
        if work == 0 {
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }
}
