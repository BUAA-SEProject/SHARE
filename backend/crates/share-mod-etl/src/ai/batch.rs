//! 命令行只回填治理索引，执行策略由后台统一管理。
use crate::scholar_tx::{Result, invalid};
use share_storage::{AppConfig, connect_pg_pool};

pub async fn run(mut args: impl Iterator<Item = String>) -> Result<()> {
    match args.next().as_deref() {
        Some("--help" | "-h") => {
            println!("使用 --backfill 在线补齐治理索引，后台按当前策略处理案件");
            return Ok(());
        }
        Some("--backfill") if args.next().is_none() => {}
        _ => return Err(invalid("请使用 --backfill 回填索引")),
    }
    let config = AppConfig::from_env()?;
    let pool = connect_pg_pool(&config.database_url, 8).await?;
    let summary = super::indexer::backfill_governance_index(&pool).await?;
    println!(
        "扫描学者 {} 人、待定署名 {} 条，新增 {} 个脏桶",
        summary.scholars, summary.contributions, summary.buckets
    );
    Ok(())
}
