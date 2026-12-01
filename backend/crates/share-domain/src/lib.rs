//! SHARE 领域层基础类型与不变式（ADR01 / ADR08 / Baseline 2.2）。
//! 本 crate 禁止依赖 HTTP 框架、数据库驱动或云厂商 SDK。

use serde::{Deserialize, Serialize};
use uuid::Uuid;

macro_rules! define_public_id {
    ($name:ident) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub Uuid);

        impl $name {
            pub fn new() -> Self {
                Self(Uuid::new_v4())
            }

            pub fn into_inner(self) -> Uuid {
                self.0
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }
    };
}

define_public_id!(AccountId);
define_public_id!(ScholarId);
define_public_id!(AchievementId);
define_public_id!(OrganizationId);
define_public_id!(TopicId);
define_public_id!(MappingId);
define_public_id!(SourceId);
define_public_id!(TaskId);
define_public_id!(ClaimId);
define_public_id!(DisputeId);
define_public_id!(SubmissionId);
define_public_id!(CorrectionId);
define_public_id!(ReviewCaseId);
define_public_id!(PrivacyRequestId);
define_public_id!(NotificationId);
define_public_id!(DeliveryAttemptId);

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

/// 学者发布状态（DI10 / states.json）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ScholarStatus {
    Candidate,
    Published,
    Hidden,
    Merged { replacement_id: ScholarId },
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

/// 认领与异议控制验证渠道（DI18 / DI32）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlChannel {
    Email,
    Orcid,
    Manual,
}

/// Outbox 独立消费者名称（ADR03 / Schema v2）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutboxConsumer {
    SearchProjector,
    StatsProjector,
    Notifier,
}

impl OutboxConsumer {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SearchProjector => "search_projector",
            Self::StatsProjector => "stats_projector",
            Self::Notifier => "notifier",
        }
    }
}

/// 冻结的跨模块 Outbox 事件字典（ADR03 / 00-foundation 契约）。
/// 写入方（`03`/`05`/`06`）与消费方（`04`/`07`/`08`）必须统一引用此处常量，禁止手写魔术字符串。
pub mod outbox_events {
    pub const PRIORITY_VISIBILITY_TIGHTEN: i16 = 1;
    pub const PRIORITY_NORMAL: i16 = 10;

    pub mod object_kind {
        pub const ACHIEVEMENT: &str = "achievement";
        pub const SCHOLAR: &str = "scholar";
        pub const CLAIM: &str = "claim";
        pub const DISPUTE: &str = "dispute";
        pub const PRIVACY_REQUEST: &str = "privacy_request";
        pub const NOTIFICATION: &str = "notification";
        pub const ORGANIZATION: &str = "organization";
        pub const TOPIC: &str = "topic";
    }

    pub mod event_type {
        pub const ACHIEVEMENT_UPSERTED: &str = "ACHIEVEMENT_UPSERTED";
        pub const ACHIEVEMENT_HIDDEN: &str = "ACHIEVEMENT_HIDDEN";
        pub const ACHIEVEMENT_MERGED: &str = "ACHIEVEMENT_MERGED";
        pub const ACHIEVEMENT_SPLIT: &str = "ACHIEVEMENT_SPLIT";
        pub const SCHOLAR_UPSERTED: &str = "SCHOLAR_UPSERTED";
        pub const SCHOLAR_HIDDEN: &str = "SCHOLAR_HIDDEN";
        pub const SCHOLAR_MERGED: &str = "SCHOLAR_MERGED";
        pub const NOTIFICATION_CREATED: &str = "NOTIFICATION_CREATED";
    }
}

/// 审计执行结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditResult {
    Succeeded,
    Failed,
}

impl AuditResult {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
        }
    }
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

/// DI17 幂等键格式校验：16—128 个可见 ASCII 字符（0x21..=0x7E）。
pub fn is_valid_idempotency_key(key: &str) -> bool {
    let bytes = key.as_bytes();
    (16..=128).contains(&bytes.len()) && bytes.iter().all(|b| (0x21..=0x7E).contains(b))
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

    #[test]
    fn idempotency_key_matches_di17_rules() {
        assert!(!is_valid_idempotency_key("too-short"));
        assert!(is_valid_idempotency_key("idem-key-1234567890"));
        assert!(!is_valid_idempotency_key("has space inside 123456"));
        assert!(!is_valid_idempotency_key(&"a".repeat(129)));
    }
}
