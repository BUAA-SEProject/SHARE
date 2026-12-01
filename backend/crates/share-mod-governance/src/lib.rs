//! 模块 `share-mod-governance`（OpenSpec Change: `openspec/changes/06-governance-taxonomy/`）
//! 职责：补录更正、合并拆分、复核队列、分类版本与隐私异议
//! 开发前请阅读对应 `proposal.md` 确认允许写入的数据库表白名单与跨模块同事务 trait。

use axum::Router;
use share_core::AppState;

pub const MODULE_ID: &str = "06-governance-taxonomy";

/// 挂载至 `/api/v1` 下的模块子路由（由 `00-foundation` 预装配，开发者只需在此添加本模块路由）。
pub fn router() -> Router<AppState> {
    Router::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_identity_matches_openspec_change() {
        assert_eq!(MODULE_ID, "06-governance-taxonomy");
        let _r: Router<AppState> = router();
    }
}
