//! 模块 `share-mod-claim`（OpenSpec Change: `openspec/changes/05-portal-claim/`）
//! 职责：学者门户展示维护、7 态认领闭环与绑定争议
//! 开发前请阅读对应 `proposal.md` 确认允许写入的数据库表白名单与跨模块同事务 trait。

use axum::Router;
use share_core::AppState;

pub const MODULE_ID: &str = "05-portal-claim";

/// 挂载至 `/api/v1` 下的模块子路由（由 `00-foundation` 预装配，开发者只需在此添加本模块路由）。
pub fn router() -> Router<AppState> {
    Router::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_identity_matches_openspec_change() {
        assert_eq!(MODULE_ID, "05-portal-claim");
        let _r: Router<AppState> = router();
    }
}
