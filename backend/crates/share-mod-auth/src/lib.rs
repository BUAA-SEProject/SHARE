//! 模块 `share-mod-auth`（OpenSpec Change: `openspec/changes/01-auth-sessions/`）
//! 职责：账号注册、激活、服务端会话、权限管理与公开能力快照（`GET /api/v1/capabilities`）
//! 开发前请阅读对应 `proposal.md` 确认允许写入的数据库表白名单与共享 `share_core::authenticate_request` 鉴权辅助。

mod account_audit;
pub mod activation;
pub mod admin;
pub mod admin_inputs;
pub mod auth_inputs;
mod http;
mod input_fields;
pub mod login;
pub mod mail;
pub mod maintenance;
mod password;
pub mod password_ops;
pub mod rate_limit;
pub mod registration;
pub mod sessions;

pub use activation::{
    AccountActive, Acknowledgement, activate_account, resend_activation,
    resend_activation_with_mailer,
};
pub use admin::{
    AccountPage, list_accounts, mask_email, set_account_status, set_account_status_from_headers,
};
pub use login::{VerifiedLoginAccount, verify_login_credentials};
pub use maintenance::{
    PendingCleanupReport, SetAdminRoleCommand, expire_pending_accounts, set_admin_role,
};
pub use password_ops::{
    change_password, confirm_password_reset, request_password_reset,
    request_password_reset_with_mailer,
};
pub use sessions::{
    AccountView, ActiveBindingSummary, LoginSession, SessionView, get_session, login, logout,
};

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State},
    routing::{get, post},
};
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
    Router::new()
        .route("/auth/register", post(http::register))
        .route("/auth/activate", post(http::activate))
        .route("/auth/resend-activation", post(http::resend))
        .route("/auth/login", post(http::login))
        .route("/auth/session", get(http::get_session))
        .route("/auth/logout", post(http::logout))
        .route(
            "/auth/password/reset-request",
            post(http::request_password_reset),
        )
        .route(
            "/auth/password/reset-confirm",
            post(http::confirm_password_reset),
        )
        .route("/auth/password/change", post(http::change_password))
        .route("/admin/accounts", get(http::list_accounts))
        .route(
            "/admin/accounts/{account_id}/role",
            post(http::set_account_role),
        )
        .route(
            "/admin/accounts/{account_id}/status",
            post(http::set_account_status),
        )
        .layer(DefaultBodyLimit::max(http::MAX_JSON_BYTES))
        .route("/capabilities", get(get_capabilities_handler))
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
