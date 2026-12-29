//! 模块 `share-mod-ops`（OpenSpec Change: `openspec/changes/08-audit-ops/`）
//! 职责：审计查询、站内通知、邮件死信重发、数据生成器与通知写入器
//! 开发前请阅读对应 `proposal.md` 确认允许写入的数据库表白名单与跨模块同事务 trait。

use axum::Router;
use share_core::{AppError, AppState, tx_handoffs::NotificationTxWriter};
use std::sync::Arc;

mod audit;
mod dead_letters;
mod http_support;
mod inbox;
mod notification_writer;
mod notifications;
mod notifier;
mod overview;
pub use notifier::send_withdraw_token;
pub use overview::warmup_cache as warmup_overview_cache;
mod retry;

pub const MODULE_ID: &str = "08-audit-ops";

/// 挂载至 `/api/v1` 下的模块子路由（由 `00-foundation` 预装配，开发者只需在此添加本模块路由）。
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/admin/inbox", axum::routing::get(inbox::get))
        .route(
            "/admin/audit-logs/{audit_id}",
            axum::routing::get(audit::detail),
        )
        .route("/admin/overview", axum::routing::get(overview::get))
        .route("/notifications", axum::routing::get(notifications::list))
        .route(
            "/notifications/{notification_id}/read",
            axum::routing::post(notifications::mark_read),
        )
        .route(
            "/admin/delivery-dead-letters/{delivery_attempt_id}/retry",
            axum::routing::post(retry::retry),
        )
        .route("/admin/audit-logs", axum::routing::get(audit::query))
        .route(
            "/admin/delivery-dead-letters",
            axum::routing::get(dead_letters::list_dead_letters),
        )
}

/// 导出供 `05-portal-claim` 与 `06-governance-taxonomy` 通过 `state.tx_services.notification` 调用的同事务通知写入器。
pub fn notification_tx_writer() -> Arc<dyn NotificationTxWriter> {
    Arc::new(notification_writer::NotificationWriter)
}

/// 由 `apps/share-projector` 循环调用的 `notifier` Outbox 消费与邮件投递 tick（返回本轮处理的事件数）。
pub async fn run_notifier_tick(state: &AppState) -> Result<usize, AppError> {
    notifier::tick(state).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_identity_matches_openspec_change() {
        assert_eq!(MODULE_ID, "08-audit-ops");
        let _r: Router<AppState> = router();
        let _w = notification_tx_writer();
    }
}
