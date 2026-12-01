//! SHARE Outbox 投影与通知后台工作进程入口（ADR03/ADR06）

fn main() {
    println!("share-projector skeleton ready (migration baseline: {})", share_storage::INITIAL_MIGRATION_PATH);
    println!("  loaded module: {}", share_mod_search::MODULE_ID);
    println!("  loaded module: {}", share_mod_stats::MODULE_ID);
    println!("  loaded module: {}", share_mod_ops::MODULE_ID);
}
