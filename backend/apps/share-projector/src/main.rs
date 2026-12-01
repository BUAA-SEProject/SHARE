//! SHARE Outbox 投影与通知后台工作进程入口（ADR03 / ADR06）。

use share_storage::{AppConfig, connect_pg_pool, ensure_initial_schema};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env().add_directive("info".parse()?))
        .json()
        .init();

    let config = AppConfig::from_env()?;
    let pool = connect_pg_pool(&config.database_url, 8).await?;
    ensure_initial_schema(&pool).await?;

    tracing::info!(
        search_module = share_mod_search::MODULE_ID,
        stats_module = share_mod_stats::MODULE_ID,
        ops_module = share_mod_ops::MODULE_ID,
        opensearch_url = %config.opensearch_url,
        "share-projector worker foundation initialized"
    );
    Ok(())
}
