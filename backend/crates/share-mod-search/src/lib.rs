//! 模块 `share-mod-search`（OpenSpec Change: `openspec/changes/04-search-projection/`）
//! 职责：OpenSearch 检索投影、加权 BM25、PIT 与逐页核对
//! 开发前请阅读对应 `proposal.md` 确认允许写入的数据库表白名单与跨模块同事务 trait。

use axum::Router;
use share_core::{AppError, AppState};

pub const MODULE_ID: &str = "04-search-projection";

/// 挂载至 `/api/v1` 下的模块子路由（由 `00-foundation` 预装配，开发者只需在此添加本模块路由）。
pub fn router() -> Router<AppState> {
    Router::new()
}

/// 由 `apps/share-projector` 循环调用的 `search_projector` Outbox 消费 tick（返回本轮处理的事件数）。
pub async fn run_projector_tick(_state: &AppState) -> Result<usize, AppError> {
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_identity_matches_openspec_change() {
        assert_eq!(MODULE_ID, "04-search-projection");
        let _r: Router<AppState> = router();
    }
}
