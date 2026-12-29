//! 模块 `share-mod-etl`（OpenSpec Change: `openspec/changes/03-etl-pipeline/`）
//! 职责：多源适配清洗、去重消歧、批次回执与存量重分类写入器
//! 开发前请阅读对应 `proposal.md` 确认允许写入的数据库表白名单与跨模块同事务 trait。

use axum::Router;
use share_core::{
    AppError, AppState,
    tx_handoffs::{AchievementLineageTxWriter, ClassificationTxWriter},
};
use std::sync::Arc;

mod affiliations;
mod ai;
pub use ai::{identity_engine, name_key};
pub mod evaluation {
    pub use crate::ai::{completion_url, parse_content, should_retry_status};
    pub use crate::ai::budget::{Usage, usage_cost_nano};
    pub use crate::ai::indexer::CREDIT_ORGS;
    pub use crate::ai::embedding::chunks;
}
mod ai_http;
pub use ai::batch::run as batch_disambiguate;
pub use ai::external_enrich::run_external_name_enrichment_tick;
pub use ai::indexer::{BackfillSummary, backfill_governance_index, enqueue_dirty_bucket};
pub use ai::worker::{
    release_owned_ai_governance_leases, request_ai_governance_shutdown,
    run_ai_governance_worker_tick,
};
pub mod award;
pub mod batch;
pub mod cie;
mod collection_http;
mod contributor;
mod details;
pub mod envelope;
pub mod evidence;
pub mod ingest;
pub mod keyword_extract;
pub mod lens;
mod lineage;
mod lineage_details;
#[cfg(test)]
mod lineage_details_tests;
#[cfg(test)]
mod lineage_tests;
mod normalize;
pub mod nsf;
pub mod openalex;
pub mod openalex_awards;
pub mod paper;
pub mod patent;
pub mod project;
mod reclassify;
#[cfg(test)]
mod reclassify_tests;
mod registration;
mod scholar_http;
pub mod scholar_input;
mod scholar_store;
// 共享事务文件也包含只供人工复核使用的函数。
#[allow(dead_code)]
#[path = "../../share-mod-governance/src/scholar_tx.rs"]
mod scholar_tx;
pub mod source;
mod transport;
mod worker;

pub use contributor::{merge_author_signals, scoped_external_key};
pub use scholar_tx::undo::{UndoResult, undo_decision_tx};
pub use worker::S3Archive;

pub const MODULE_ID: &str = "03-etl-pipeline";

/// 挂载至 `/api/v1` 下的模块子路由（由 `00-foundation` 预装配，开发者只需在此添加本模块路由）。
pub fn router() -> Router<AppState> {
    use axum::routing::{get, post, put};
    Router::new()
        .route("/admin/collection/lookup", get(collection_http::lookup))
        .route(
            "/admin/collection/estimate",
            post(collection_http::estimate),
        )
        .route("/admin/ai/runs", get(ai_http::recent))
        .route("/admin/ai/runs/{run_id}", get(ai_http::detail))
        .route("/admin/ai/runs/{run_id}/items", get(ai_http::items))
        .route("/admin/ai/governance/overview", get(ai_http::overview))
        .route("/admin/ai/governance/policy", put(ai_http::policy))
        .route("/admin/ai/governance/sweep", post(ai_http::sweep))
        .route("/admin/ai/governance/cases", get(ai_http::cases))
        .route(
            "/admin/ai/governance/cases/{case_id}/decide",
            post(ai_http::decide),
        )
        .route("/admin/ai/governance/decisions", get(ai_http::stream))
        .route(
            "/admin/ai/governance/decisions/{decision_id}/undo",
            post(ai_http::undo_decision),
        )
        .route("/portal/suggested-contributions", get(ai_http::suggested))
        .route(
            "/portal/suggested-contributions/{case_id}/respond",
            post(ai_http::respond),
        )
        .route("/admin/ai/extract-awards", post(ai_http::extract_awards))
        .route(
            "/admin/ai/scholar-candidates",
            get(ai_http::scholar_candidates),
        )
        .route(
            "/admin/ai/disambiguate-scholars",
            post(ai_http::disambiguate_scholars),
        )
        .route(
            "/admin/ai/dismiss-candidate",
            post(ai_http::dismiss_candidate),
        )
        .route("/admin/scholars", post(scholar_http::create_scholar))
}

/// 导出供 `06-governance-taxonomy` 通过 `state.tx_services.classification` 调用的存量重分类写入器。
pub fn classification_tx_writer() -> Arc<dyn ClassificationTxWriter> {
    Arc::new(reclassify::Writer)
}

/// 导出供 `06-governance-taxonomy` 通过 `state.tx_services.achievement_lineage` 调用的
/// 成果合并/拆分同事务来源迁移与机构关系重建写入器（DI14 / AC21 / AC22）。
pub fn achievement_lineage_tx_writer() -> Arc<dyn AchievementLineageTxWriter> {
    Arc::new(lineage::Writer)
}

/// 由 `apps/share-collector` 循环调用的 ETL 批次处理 tick（返回本轮处理的批次数）。
pub async fn run_batch_worker_tick(state: &AppState) -> Result<usize, AppError> {
    worker::tick(state).await
}

/// 预热 AI 自动治理总览及覆盖率缓存，供 `share-api` 启动时异步调用。
pub async fn warmup_ai_governance_cache(pool: &sqlx::PgPool) -> Result<(), AppError> {
    ai_http::warmup_overview_cache(pool).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_identity_matches_openspec_change() {
        assert_eq!(MODULE_ID, "03-etl-pipeline");
        let _r: Router<AppState> = router();
        let _w1 = classification_tx_writer();
        let _w2 = achievement_lineage_tx_writer();
    }
}
