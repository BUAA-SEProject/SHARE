//! 模块 `share-mod-auth`（OpenSpec Change: `openspec/changes/01-auth-sessions/`）
//! 职责：账号注册、激活、服务端会话与权限管理
//! 开发前请阅读对应 `proposal.md` 确认允许写入的数据库表白名单与跨模块同事务 trait。

use axum::Router;
use share_core::AppState;

pub const MODULE_ID: &str = "01-auth-sessions";

/// 挂载至 `/api/v1` 下的模块子路由（由 `00-foundation` 预装配，开发者只需在此添加本模块路由）。
pub fn router() -> Router<AppState> {
    Router::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_identity_matches_openspec_change() {
        assert_eq!(MODULE_ID, "01-auth-sessions");
        let _r: Router<AppState> = router();
    }
}
