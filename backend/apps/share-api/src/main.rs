//! SHARE API 服务入口（ADR06/ADR08）

fn main() {
    println!("share-api skeleton ready (migration baseline: {})", share_storage::INITIAL_MIGRATION_PATH);
    println!("  loaded module: {}", share_mod_auth::MODULE_ID);
    println!("  loaded module: {}", share_mod_collection::MODULE_ID);
    println!("  loaded module: {}", share_mod_etl::MODULE_ID);
    println!("  loaded module: {}", share_mod_search::MODULE_ID);
    println!("  loaded module: {}", share_mod_claim::MODULE_ID);
    println!("  loaded module: {}", share_mod_governance::MODULE_ID);
    println!("  loaded module: {}", share_mod_stats::MODULE_ID);
    println!("  loaded module: {}", share_mod_ops::MODULE_ID);
}
