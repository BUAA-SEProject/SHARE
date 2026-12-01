//! 模块 `share-mod-collection`（OpenSpec Change: `openspec/changes/02-collection-control/`）
//! 职责：来源登记、文件上传预览、采集任务调度控制与同事务写入器导出
//! 开发前请阅读对应 `proposal.md` 确认允许写入的数据库表白名单与跨模块同事务 trait。

use axum::Router;
use share_core::{
    AppError, AppState,
    tx_handoffs::{CollectionTaskTxWriter, ManualSourceTxWriter, UnimplementedTxWriter},
};
use std::sync::Arc;

pub const MODULE_ID: &str = "02-collection-control";

/// 挂载至 `/api/v1` 下的模块子路由（由 `00-foundation` 预装配，开发者只需在此添加本模块路由）。
pub fn router() -> Router<AppState> {
    Router::new()
}

/// 导出供 `03-etl-pipeline` 通过 `state.tx_services.collection_task` 调用的同事务写入器。
/// 02 开发者实现自身 struct 后，将此处返回值替换为真实实现即可生效，无需修改 `apps/`。
pub fn collection_task_tx_writer() -> Arc<dyn CollectionTaskTxWriter> {
    Arc::new(UnimplementedTxWriter)
}

/// 导出供 `06-governance-taxonomy` 通过 `state.tx_services.manual_source` 调用的 `manual_public` 登记器。
pub fn manual_source_tx_writer() -> Arc<dyn ManualSourceTxWriter> {
    Arc::new(UnimplementedTxWriter)
}

/// 由 `apps/share-collector` 循环调用的采集调度 tick（返回本轮派发的任务数）。
pub async fn run_scheduler_tick(_state: &AppState) -> Result<usize, AppError> {
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_identity_matches_openspec_change() {
        assert_eq!(MODULE_ID, "02-collection-control");
        let _r: Router<AppState> = router();
        let _w1 = collection_task_tx_writer();
        let _w2 = manual_source_tx_writer();
    }
}
