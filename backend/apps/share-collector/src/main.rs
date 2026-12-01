//! SHARE 采集与 ETL 后台工作进程入口（ADR02/ADR06）

fn main() {
    println!("share-collector skeleton ready (migration baseline: {})", share_storage::INITIAL_MIGRATION_PATH);
    println!("  loaded module: {}", share_mod_collection::MODULE_ID);
    println!("  loaded module: {}", share_mod_etl::MODULE_ID);
}
