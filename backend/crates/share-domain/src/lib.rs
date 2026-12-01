//! SHARE 领域层基础类型与不变式（ADR01 / ADR08 / Baseline 2.2）。
//! 本 crate 禁止依赖 HTTP 框架、数据库驱动或云厂商 SDK。

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// 强类型公开标识包装，避免不同业务对象 UUID 在编译期混传（DI05 / ADR08）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AccountId(pub Uuid);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ScholarId(pub Uuid);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AchievementId(pub Uuid);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct OrganizationId(pub Uuid);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ClaimId(pub Uuid);

/// 数据范围（DI20 / BR06）：真实数据与模拟演示严格分离。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DataScope {
    Real,
    Simulated,
    Mixed,
}

/// 四类互斥学术成果类型（DI06）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AchievementType {
    Paper,
    Patent,
    Project,
    Award,
}

/// 成果发布状态（DI11 / states.json）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum AchievementStatus {
    PendingReview,
    Published,
    Hidden,
    Merged { replacement_id: AchievementId },
    Split { replacement_ids: Vec<AchievementId> },
    Rejected,
}

/// 认领申请 7 态生命周期（DI18 / states.json）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClaimStatus {
    Submitted,
    Verifying,
    NeedsSupplement,
    PendingReview,
    Approved,
    Rejected,
    Withdrawn,
}

/// 控制验证独立状态（DI18 / SP04）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlStatus {
    Unverified,
    Verified,
    Expired,
    Failed,
    ManualVerified,
}

/// 统一错误响应体（DI04 / 04-认领认证接口与规模验收.md §3）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ErrorResponse {
    pub code: String,
    pub message: String,
    pub request_id: String,
    pub retryable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<serde_json::Value>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_response_rejects_unknown_fields() {
        let raw = r#"{"code":"INVALID","message":"bad","request_id":"req-1","retryable":false,"extra":1}"#;
        let parsed: Result<ErrorResponse, _> = serde_json::from_str(raw);
        assert!(parsed.is_err(), "DI30 requires unknown fields to be rejected");
    }

    #[test]
    fn achievement_status_tagged_serialization() {
        let rep = AchievementId(Uuid::nil());
        let st = AchievementStatus::Merged { replacement_id: rep };
        let val = serde_json::to_value(&st).expect("serialize");
        assert_eq!(val["status"], "merged");
        assert_eq!(val["replacement_id"], "00000000-0000-0000-0000-000000000000");
    }
}
