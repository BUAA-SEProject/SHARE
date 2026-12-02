//! 模块 `share-mod-auth`（OpenSpec Change: `openspec/changes/01-auth-sessions/`）
//! 职责：账号注册、激活、服务端会话、权限管理与公开能力快照（`GET /api/v1/capabilities`）
//! 开发前请阅读对应 `proposal.md` 确认允许写入的数据库表白名单与共享 `share_core::authenticate_request` 鉴权辅助。

pub mod admin_inputs;
pub mod auth_inputs;
mod input_fields;
pub mod registration;

use axum::{Json, Router, extract::State, routing::get};
use share_core::AppState;
use share_storage::CapabilitiesSnapshot;

pub const MODULE_ID: &str = "01-auth-sessions";

/// `get_capabilities`（GET `/api/v1/capabilities`，DI24 / AC59）：
/// 仅返回公开布尔能力快照，不回显任何外部密钥、SMTP 主机或凭据明文。
async fn get_capabilities_handler(State(state): State<AppState>) -> Json<CapabilitiesSnapshot> {
    Json(state.config.capabilities())
}

/// 挂载至 `/api/v1` 下的模块子路由（由 `00-foundation` 预装配，本模块是 `/capabilities` 的唯一路由所有者）。
pub fn router() -> Router<AppState> {
    Router::new().route("/capabilities", get(get_capabilities_handler))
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
