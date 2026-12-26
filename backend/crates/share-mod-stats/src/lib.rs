//! 模块 `share-mod-stats`（OpenSpec Change: `openspec/changes/07-stats-coauthor/`）
//! 职责：统计汇总与交互式合作网络最短路径
//! 开发前请阅读对应 `proposal.md` 确认允许写入的数据库表白名单与跨模块同事务 trait。

use std::sync::Arc;

use axum::{Extension, Router, routing::post};
use share_core::{AppError, AppState};

pub mod collaboration;
mod collaboration_http;
mod collaboration_store;
mod home_overview;
mod keyword_hygiene;
mod keyword_insights;
mod projector;
pub use projector::{has_urgent_takedown_pending, rebuild_statistics, request_statistics_rebuild};
mod statistics;
mod team_atlas;
mod team_clustering;
pub use team_atlas::refresh_team_atlases;

pub const MODULE_ID: &str = "07-stats-coauthor";

/// 挂载至 `/api/v1` 下的模块子路由（由 `00-foundation` 预装配，开发者只需在此添加本模块路由）。
pub fn router() -> Router<AppState> {
    let statistics = Arc::new(statistics::StatisticsService::default());
    collaboration_http::routes()
        .merge(keyword_insights::routes())
        .merge(home_overview::routes())
        .route(
            "/statistics/query",
            post(statistics::query).layer(Extension(statistics)),
        )
}

/// 由 `apps/share-projector` 循环调用的 `stats_projector` Outbox 消费 tick（返回本轮处理的事件数）。
pub async fn run_projector_tick(state: &AppState) -> Result<usize, AppError> {
    projector::run(&state.pool).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_identity_matches_openspec_change() {
        assert_eq!(MODULE_ID, "07-stats-coauthor");
        let _r: Router<AppState> = router();
    }
}
