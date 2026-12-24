//! 模块 `share-mod-governance`（OpenSpec Change: `openspec/changes/06-governance-taxonomy/`）
//! 职责：补录更正、合并拆分、复核队列、分类版本、隐私异议与自动建案写入器
//! 开发前请阅读对应 `proposal.md` 确认允许写入的数据库表白名单与跨模块同事务 trait。

mod change_requests;
mod common;
mod contexts;
mod field_decisions;
mod lineage;
mod organizations;
mod privacy;
mod publications;
mod review_cases;
mod scholar_tx;
mod specifications;
mod taxonomy;

use axum::{
    Router,
    routing::{get, post},
};
pub use lineage::{SourcePersonMappingIds, source_person_mapping_id};
pub use privacy::VerifiedContactMailer;
pub use scholar_tx::undo::{UndoConflict, UndoResult, undo_decision_tx};
use share_core::{AppState, tx_handoffs::ReviewCaseTxWriter};
use std::sync::Arc;

pub const MODULE_ID: &str = "06-governance-taxonomy";

/// 挂载至 `/api/v1` 下的模块子路由（由 `00-foundation` 预装配，开发者只需在此添加本模块路由）。
pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/correction-targets/{target_type}/{target_id}",
            get(contexts::correction_target),
        )
        .route(
            "/admin/entities/{entity_type}/{entity_id}",
            get(contexts::entity),
        )
        .route("/admin/organizations/{org_id}", get(organizations::get_organization))
        .route("/admin/privacy-requests", get(privacy::list_requests))
        .route("/admin/contributions/batch-link", post(publications::batch_link))
        .route(
            "/admin/achievements/merge",
            post(lineage::merge_achievements),
        )
        .route(
            "/admin/achievements/{achievement_id}/split",
            post(lineage::split_achievement),
        )
        .route("/admin/scholars/merge", post(lineage::merge_scholars))
        .route(
            "/admin/scholars/{scholar_id}/split",
            post(lineage::split_scholar),
        )
        .route(
            "/governance-issues",
            post(review_cases::submit_governance_issue),
        )
        .route("/privacy-requests", post(privacy::submit_privacy_request))
        .route(
            "/privacy-requests/{privacy_request_id}",
            get(privacy::get_privacy_request),
        )
        .route(
            "/privacy-requests/{privacy_request_id}/withdraw",
            post(privacy::withdraw_privacy_request),
        )
        .route(
            "/admin/privacy-requests/{privacy_request_id}/decision",
            post(privacy::decide_privacy_request),
        )
        .route("/topics", get(taxonomy::list_topics))
        .route("/admin/topics", post(taxonomy::save_topic))
        .route(
            "/admin/classification-mappings",
            get(taxonomy::list_mappings).post(taxonomy::save_classification_mapping),
        )
        .route(
            "/admin/classification-mappings/{mapping_id}/approve",
            post(taxonomy::approve_classification_mapping),
        )
        .route(
            "/admin/classification-mappings/{mapping_id}/retire",
            post(taxonomy::retire_classification_mapping),
        )
        .route(
            "/admin/reclassification-tasks",
            post(taxonomy::reclassify_records),
        )
        .route(
            "/admin/reclassification-tasks/{task_id}",
            get(taxonomy::get_reclassification_task),
        )
        .route(
            "/admin/field-decisions/manual",
            post(field_decisions::set_manual_override),
        )
        .route(
            "/admin/field-decisions/clear",
            post(field_decisions::clear_manual_override),
        )
        .route("/submissions", post(change_requests::save_submission))
        .route(
            "/submissions/{submission_id}/submit",
            post(change_requests::submit_submission),
        )
        .route(
            "/submissions/{submission_id}/withdraw",
            post(change_requests::withdraw_submission),
        )
        .route(
            "/admin/submissions/{submission_id}/decision",
            post(change_requests::decide_submission),
        )
        .route("/corrections", post(change_requests::save_correction))
        .route(
            "/corrections/{correction_id}/submit",
            post(change_requests::submit_correction),
        )
        .route(
            "/corrections/{correction_id}/withdraw",
            post(change_requests::withdraw_correction),
        )
        .route(
            "/admin/corrections/{correction_id}/decision",
            post(change_requests::decide_correction),
        )
        .route(
            "/change-requests/{record_type}/{record_id}",
            get(change_requests::get_submission_or_correction),
        )
        .route(
            "/change-requests",
            get(change_requests::list_submissions_and_corrections),
        )
        .route("/organizations", get(organizations::search_organizations))
        .route(
            "/admin/organizations",
            post(organizations::save_organization),
        )
        .route(
            "/admin/organizations/merge",
            post(organizations::merge_organizations),
        )
        .route("/admin/review-cases", get(review_cases::list_review_cases))
        .route(
            "/review-cases/{case_id}",
            get(review_cases::get_review_case),
        )
        .route(
            "/admin/review-cases/{case_id}/resolve",
            post(review_cases::resolve_review_case),
        )
        .route(
            "/admin/contributions/{contribution_id}/link",
            post(publications::link_contributor),
        )
        .route(
            "/admin/contributions/{contribution_id}/status",
            post(publications::set_contribution_status),
        )
        .route(
            "/admin/publications/status",
            post(publications::set_publication),
        )
        .route(
            "/admin/candidates/reject",
            post(publications::reject_candidate),
        )
}

/// 导出供 `03-etl-pipeline` 通过 `state.tx_services.review_case` 调用的自动复核建案写入器。
pub fn review_case_tx_writer() -> Arc<dyn ReviewCaseTxWriter> {
    Arc::new(review_cases::GovernanceReviewCaseWriter)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_identity_matches_openspec_change() {
        assert_eq!(MODULE_ID, "06-governance-taxonomy");
        let _r: Router<AppState> = router();
        let _w = review_case_tx_writer();
    }
}
