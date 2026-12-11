//! 模块 `share-mod-claim`（OpenSpec Change: `openspec/changes/05-portal-claim/`）
//! 职责：学者门户展示维护、7 态认领闭环、绑定争议与绑定撤销写入器
//! 开发前请阅读对应 `proposal.md` 确认允许写入的数据库表白名单与跨模块同事务 trait。

use axum::Router;
use share_core::{AppState, tx_handoffs::BindingTxWriter};
use std::sync::Arc;

pub mod claims;
mod disputes;
mod handoffs;
mod http;
pub mod input;
mod orcid;
pub use handoffs::run_claim_maintenance_tick;

pub const MODULE_ID: &str = "05-portal-claim";

/// 挂载至 `/api/v1` 下的模块子路由（由 `00-foundation` 预装配，开发者只需在此添加本模块路由）。
pub fn router() -> Router<AppState> {
    http::router()
        .merge(disputes::router())
        .merge(orcid::router())
}

/// 导出供 `06-governance-taxonomy` 通过 `state.tx_services.binding` 调用的隐藏门户撤销绑定写入器。
pub fn binding_tx_writer() -> Arc<dyn BindingTxWriter> {
    Arc::new(handoffs::PrivacyBindingWriter)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_identity_matches_openspec_change() {
        assert_eq!(MODULE_ID, "05-portal-claim");
        let _r: Router<AppState> = router();
        let _w = binding_tx_writer();
    }
}
