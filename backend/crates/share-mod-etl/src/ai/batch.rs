//! 命令行支持回填治理索引与存量污染修复，执行策略由后台统一管理。
use crate::scholar_tx::{Result, invalid};
use share_storage::{AppConfig, connect_pg_pool};

pub async fn run(mut args: impl Iterator<Item = String>) -> Result<()> {
    match args.next().as_deref() {
        Some("--help" | "-h") => {
            println!(
                "用法:\n  --backfill                    在线补齐治理索引，后台按优先级处理脏桶\n  --repair-governance [--apply] 审计并修复不同全名误并、污染姓名键与无效脏桶（默认只读预演，传 --apply 执行写入）"
            );
            Ok(())
        }
        Some("--backfill") if args.next().is_none() => {
            let config = AppConfig::from_env()?;
            let pool = connect_pg_pool(&config.database_url, 8).await?;
            let summary = super::indexer::backfill_governance_index(&pool).await?;
            println!(
                "扫描学者 {} 人、待定署名 {} 条，新增 {} 个脏桶",
                summary.scholars, summary.contributions, summary.buckets
            );
            Ok(())
        }
        Some("--repair-governance") => {
            let apply = match args.next().as_deref() {
                None => false,
                Some("--apply") if args.next().is_none() => true,
                _ => return Err(invalid("参数无效，仅支持 --repair-governance [--apply]")),
            };
            let config = AppConfig::from_env()?;
            let pool = connect_pg_pool(&config.database_url, 8).await?;
            let summary = super::repair::run_repair(&pool, apply).await?;
            println!(
                "{}",
                serde_json::to_string_pretty(&summary)
                    .unwrap_or_else(|_| format!("{summary:?}"))
            );
            Ok(())
        }
        _ => Err(invalid("请使用 --backfill 或 --repair-governance [--apply]")),
    }
}
