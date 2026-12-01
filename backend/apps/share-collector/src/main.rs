//! SHARE 采集与 ETL 后台工作进程入口（ADR02 / ADR06）。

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
        collection_module = share_mod_collection::MODULE_ID,
        etl_module = share_mod_etl::MODULE_ID,
        "share-collector worker foundation initialized"
    );
    Ok(())
}
